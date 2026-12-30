//! BLE microphone product transport: GATT profile, naming, session policy.
//!
//! Nothing streams by default. A host must subscribe to the audio
//! characteristic (CCCD) and the user must arm transmission with the OK key;
//! either side backing out stops the stream, and a disconnect resets every
//! per-connection decision. Audio payloads carry wrapping sequence numbers so
//! the receiver can conceal dropped frames.
//!
//! Board bring-up, pin assignment, and the audio service future live in
//! [`passport_bsp::run`]; this module owns the controller, the link pump,
//! and the advertise/session futures only.
//!
//! UUID family: service `8c1f0001-2a0c-4d9a-bc7f-a1b2c3d4e5f0`, audio
//! `8c1f0002-…`, control `8c1f0003-…`, status `8c1f0004-…`. The receiver
//! matches the canonical form, so it tolerates either byte order.
use crate::{
    air_mouse::{CONFIG_BYTES, MouseConfig},
    ble_keyboard::{DeviceInformationService, KeyboardService},
    bonding::BondStore,
    mic::{LinkState, MicLink},
    modes::DeviceSettings,
};
use embassy_futures::select::{Either, select};
use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use esp_println::println;
use passport_bsp::ble::{Connector, FlashStorage};
use passport_core::adpcm;
use trouble_host::prelude::*;

const CONNECTIONS_MAX: usize = 1;
const L2CAP_CHANNELS_MAX: usize = 3; // ATT, signaling and security manager
/// Advertised device name; the Mac receiver scans for it.
pub const NAME: &str = "Passport Mic";

#[gatt_server(connections_max = CONNECTIONS_MAX, mutex_type = NoopRawMutex, attribute_table_size = 64)]
struct MicServer {
    #[gatt_service(uuid = "8c1f0001-2a0c-4d9a-bc7f-a1b2c3d4e5f0")]
    mic: MicService,
    keyboard: KeyboardService,
    _information: DeviceInformationService,
}

#[gatt_service(uuid = "8c1f0001-2a0c-4d9a-bc7f-a1b2c3d4e5f0")]
struct MicService {
    /// 20 ms IMA ADPCM frames (166 bytes) with sequence numbers. Notify-only:
    /// no audio can be pulled by a host that has not subscribed.
    #[characteristic(uuid = "8c1f0002-2a0c-4d9a-bc7f-a1b2c3d4e5f0", value = [0; 166], notify)]
    audio: [u8; 166],
    /// Control channel:
    /// - `[0]` stops microphone streaming remotely (starting stays behind OK).
    /// - `[1, <16-byte MouseConfig>]` updates air-mouse tuning and persists to NVS.
    #[characteristic(uuid = "8c1f0003-2a0c-4d9a-bc7f-a1b2c3d4e5f0", value = [0; 1 + CONFIG_BYTES], write)]
    control: [u8; 1 + CONFIG_BYTES],
    /// `[state, armed, dropped u32 LE, seq u16 LE, <16-byte MouseConfig>]`;
    /// state: 0 advertising, 1 connected, 2 streaming.
    #[characteristic(uuid = "8c1f0004-2a0c-4d9a-bc7f-a1b2c3d4e5f0", value = [0; 8 + CONFIG_BYTES], read)]
    status: [u8; 8 + CONFIG_BYTES],
}

fn status_bytes(link: &MicLink) -> [u8; 8 + CONFIG_BYTES] {
    let state = match link.state() {
        LinkState::Advertising => 0u8,
        LinkState::Connected => 1,
        LinkState::Streaming => 2,
    };
    let mut value = [0u8; 8 + CONFIG_BYTES];
    value[0] = state;
    value[1] = u8::from(link.armed());
    value[2..6].copy_from_slice(&link.dropped().to_le_bytes());
    value[6..8].copy_from_slice(&link.seq().to_le_bytes());
    value[8..].copy_from_slice(&link.mouse.config().to_bytes());
    value
}

/// HCI controller handle: the board hands over the raw connector, the host
/// stack sizing (command slots) is a product decision.
type Hci<'d> = ExternalController<Connector<'d>, 10>;

/// Product transport entry: host stack, GATT table, advertise/session loop.
/// Drives the HCI runner alongside the session; never returns.
pub async fn serve(connector: Connector<'_>, flash: FlashStorage<'static>, link: &MicLink) -> ! {
    let hci: Hci = ExternalController::new(connector);
    let address = passport_bsp::ble::identity_address();
    let mut bonds = BondStore::new(flash).expect("NVS bond storage");
    let (mut saved_bond, mut saved_notifications) = match bonds.load().expect("NVS bond load") {
        Some((bond, notifications)) => (Some(bond), notifications),
        None => (None, 0),
    };
    let saved_mouse = match bonds.load_mouse_config() {
        Ok(Some(bytes)) => MouseConfig::from_bytes(&bytes).unwrap_or_default(),
        Ok(None) => MouseConfig::DEFAULT,
        Err(e) => {
            println!("mouse config load failed {:?}", e);
            MouseConfig::DEFAULT
        }
    };
    link.mouse.set_config(saved_mouse);
    let saved_settings = match bonds.load_device_settings() {
        Ok(Some(bytes)) => DeviceSettings::from_bytes(&bytes).unwrap_or_default(),
        Ok(None) => DeviceSettings::DEFAULT,
        Err(e) => {
            println!("device settings load failed {:?}", e);
            DeviceSettings::DEFAULT
        }
    };
    link.set_loaded_settings(saved_settings);
    let mut resources: HostResources<DefaultPacketPool, CONNECTIONS_MAX, L2CAP_CHANNELS_MAX> =
        HostResources::new();
    // The BLE controller enables the hardware entropy source before this call.
    let mut rng = esp_hal::rng::Trng::try_new().expect("BLE entropy source");
    let stack = trouble_host::new(hci, &mut resources)
        .set_random_address(Address::random(address))
        .set_random_generator_seed(&mut rng)
        .set_io_capabilities(IoCapabilities::DisplayYesNo);
    if let Some(bond) = &saved_bond {
        stack
            .add_bond_information(bond.clone())
            .expect("restore Mac bond");
    }
    let Host {
        mut peripheral,
        mut runner,
        ..
    } = stack.build();
    let server = MicServer::new_with_config(GapConfig::Peripheral(PeripheralConfig {
        name: NAME,
        appearance: &appearance::human_interface_device::KEYBOARD,
    }))
    .expect("gatt table");
    let _ = server.set(&server.mic.status, &status_bytes(link));

    // Advertisement: flags plus the on-air (little endian, byte-reversed)
    // service UUID; the name goes in the scan response.
    const SERVICE_UUID_LE: [u8; 16] = [
        0xf0, 0xe5, 0xd4, 0xc3, 0xb2, 0xa1, 0x7f, 0xbc, 0x9a, 0x4d, 0x0c, 0x2a, 0x01, 0x00, 0x1f,
        0x8c,
    ];
    let mut adv = [0u8; 31];
    let adv_len = AdStructure::encode_slice(
        &[
            AdStructure::Flags(LE_GENERAL_DISCOVERABLE | BR_EDR_NOT_SUPPORTED),
            AdStructure::ServiceUuids16(&[[0x12, 0x18]]),
            // GAP Appearance AD type: HID keyboard, little endian.
            AdStructure::Unknown {
                ty: 0x19,
                data: &[0xc1, 0x03],
            },
            AdStructure::ServiceUuids128(&[SERVICE_UUID_LE]),
        ],
        &mut adv,
    )
    .expect("advertisement fits");
    let mut scan = [0u8; 31];
    let scan_len = AdStructure::encode_slice(
        &[AdStructure::CompleteLocalName(NAME.as_bytes())],
        &mut scan,
    )
    .expect("scan response fits");

    let serve = async {
        loop {
            flush_settings(&mut bonds, link);
            link.reset_session();
            let acceptor = match peripheral
                .advertise(
                    &Default::default(),
                    Advertisement::ConnectableScannableUndirected {
                        adv_data: &adv[..adv_len],
                        scan_data: &scan[..scan_len],
                    },
                )
                .await
            {
                Ok(acceptor) => acceptor,
                Err(e) => {
                    println!("adv error {:?}", e);
                    embassy_time::Timer::after_millis(2000).await;
                    continue;
                }
            };
            let conn = match select(acceptor.accept(), wait_settings_save(link)).await {
                Either::First(Ok(conn)) => conn,
                Either::First(Err(e)) => {
                    println!("accept error {:?}", e);
                    continue;
                }
                Either::Second(()) => {
                    flush_settings(&mut bonds, link);
                    continue;
                }
            };
            conn.set_bondable(true).expect("bondable connection");
            if let Err(e) = conn.request_security() {
                println!("security request failed {:?}", e);
                continue;
            }
            let conn = match conn.with_attribute_server(&server) {
                Ok(conn) => conn,
                Err(e) => {
                    println!("gatt attach error {:?}", e);
                    continue;
                }
            };
            // A 166-byte notification needs 173 bytes with ATT/L2CAP headers.
            // Avoid seven link-layer fragments on the default 27-byte link.
            if let Err(e) = conn.raw().update_data_length(&stack, 251, 2120).await {
                println!("BLE length update {:?}", e);
            }
            let params = ConnectParams {
                min_connection_interval: embassy_time::Duration::from_millis(15),
                max_connection_interval: embassy_time::Duration::from_millis(15),
                max_latency: 0,
                supervision_timeout: embassy_time::Duration::from_secs(4),
                min_event_length: embassy_time::Duration::from_millis(0),
                max_event_length: embassy_time::Duration::from_millis(15),
            };
            if let Err(e) = conn.raw().update_connection_params(&stack, &params).await {
                println!("BLE interval update {:?}", e);
            }
            println!("ble connected");
            link.set_link_state(LinkState::Connected);
            let mut last_status = [u8::MAX; 8 + CONFIG_BYTES];
            let mut mtu_warned = false;
            let mut report_subscribed = false;
            let mut boot_subscribed = false;
            let mut mouse_subscribed = false;
            let mut boot_protocol = false;
            let mut suspended = false;
            let mut confirm_pending = false;
            let mut restored_notifications = false;
            let mut subscriptions_written = 0u8;
            let mut next_key_report = embassy_time::Instant::now();
            let mut next_mouse_report = embassy_time::Instant::now();
            let _ = server.set(&server.keyboard.protocol, &1);
            let _ = server.set(&server.keyboard.input, &[0; 8]);
            let _ = server.set(&server.keyboard.boot_input, &[0; 8]);
            let _ = server.set(&server.keyboard.mouse_input, &[0; 3]);
            'session: loop {
                let pump = embassy_time::Timer::after_millis(4);
                match select(conn.next(), pump).await {
                    Either::First(GattConnectionEvent::Disconnected { reason }) => {
                        link.reset_session();
                        println!("ble disconnected {:?}", reason);
                        break 'session;
                    }
                    Either::First(GattConnectionEvent::PassKeyConfirm(code)) => {
                        link.mouse.set_ready(false);
                        confirm_pending = true;
                        link.keyboard.set_pairing_code(Some(code.value()));
                    }
                    Either::First(GattConnectionEvent::PassKeyDisplay(code)) => {
                        link.mouse.set_ready(false);
                        confirm_pending = false;
                        link.keyboard.set_pairing_code(Some(code.value()));
                    }
                    Either::First(GattConnectionEvent::PairingComplete { bond, .. }) => {
                        link.keyboard.set_pairing_code(None);
                        confirm_pending = false;
                        if let Some(bond) = bond.filter(|b| b.is_bonded)
                            && saved_bond.as_ref() != Some(&bond)
                        {
                            let notifications = u8::from(report_subscribed)
                                | (u8::from(boot_subscribed) << 1)
                                | (u8::from(mouse_subscribed) << 2);
                            match bonds.save(&bond, notifications) {
                                Ok(()) => {
                                    saved_bond = Some(bond);
                                    saved_notifications = notifications;
                                    println!("Mac bond saved");
                                }
                                Err(e) => println!("bond save failed {:?}", e),
                            }
                        }
                    }
                    Either::First(GattConnectionEvent::PairingFailed(_)) => {
                        // Some stack errors include security data; never print them.
                        println!("pairing failed; reconnect to retry");
                        break 'session;
                    }
                    Either::First(GattConnectionEvent::Gatt {
                        event: GattEvent::Write(write),
                    }) => {
                        let handle = write.handle();
                        if Some(handle) == server.keyboard.input.cccd_handle {
                            subscriptions_written |= 1;
                            report_subscribed = write.data() == [1, 0];
                            link.keyboard.set_ready(false);
                        } else if Some(handle) == server.keyboard.boot_input.cccd_handle {
                            subscriptions_written |= 2;
                            boot_subscribed = write.data() == [1, 0];
                            link.keyboard.set_ready(false);
                        } else if Some(handle) == server.keyboard.mouse_input.cccd_handle {
                            subscriptions_written |= 4;
                            mouse_subscribed = write.data() == [1, 0];
                            link.mouse.set_ready(false);
                        } else if handle == server.keyboard.protocol.handle {
                            if !matches!(write.data(), [0] | [1]) {
                                if let Ok(reply) = write.reject(AttErrorCode::VALUE_NOT_ALLOWED) {
                                    reply.send().await;
                                }
                                continue;
                            }
                            boot_protocol = write.data() == [0];
                            link.keyboard.set_ready(false);
                            link.mouse.set_ready(false);
                        } else if handle == server.keyboard.control.handle {
                            suspended = write.data() != [1];
                            link.keyboard.set_ready(false);
                            link.mouse.set_ready(false);
                        }
                        if Some(handle) == server.mic.audio.cccd_handle {
                            let on = write.data() == [0x01, 0x00].as_slice();
                            link.set_subscribed(on);
                            if on {
                                link.clear_queue();
                                println!("audio subscribed");
                            } else {
                                // Unsubscribing disarms: audio never resumes
                                // without another explicit OK press.
                                link.set_armed(false);
                                link.clear_queue();
                                println!("audio unsubscribed");
                            }
                        } else if handle == server.mic.control.handle {
                            match write.data() {
                                [0] => {
                                    link.set_armed(false);
                                    link.clear_queue();
                                    println!("remote stop");
                                }
                                [1, payload @ ..] => {
                                    let Some(cfg) = MouseConfig::from_bytes(payload) else {
                                        if let Ok(reply) =
                                            write.reject(AttErrorCode::VALUE_NOT_ALLOWED)
                                        {
                                            reply.send().await;
                                        }
                                        continue;
                                    };
                                    let bytes = cfg.to_bytes();
                                    link.mouse.set_config(cfg);
                                    let status = status_bytes(link);
                                    let _ = server.set(&server.mic.status, &status);
                                    last_status = status;
                                    if let Err(e) = bonds.save_mouse_config(&bytes) {
                                        println!("mouse config save failed {:?}", e);
                                    } else {
                                        println!(
                                            "mouse config saved min={} max={} dz={}",
                                            cfg.min_gain_x10, cfg.max_gain_x10, cfg.dead_zone_x100
                                        );
                                    }
                                }
                                _ => {
                                    if let Ok(reply) = write.reject(AttErrorCode::VALUE_NOT_ALLOWED)
                                    {
                                        reply.send().await;
                                    }
                                    continue;
                                }
                            }
                        }
                        if let Ok(reply) = write.accept() {
                            reply.send().await;
                        }
                    }
                    Either::First(GattConnectionEvent::Gatt { event }) => {
                        if let Ok(reply) = event.accept() {
                            reply.send().await;
                        }
                    }
                    Either::First(_) => {}
                    Either::Second(_) => {
                        flush_settings(&mut bonds, link);
                        if confirm_pending && link.keyboard.take_confirmation() {
                            if conn.pass_key_confirm().is_err() {
                                break 'session;
                            }
                            confirm_pending = false;
                        }
                        let encrypted = conn.raw().security_level().is_ok_and(|s| s.encrypted());
                        // Bonded hosts may remember subscriptions and omit CCCD
                        // writes on reconnect. Restore only for the encrypted,
                        // recognized peer, and respect any fresh subscription.
                        if encrypted && !restored_notifications {
                            restored_notifications = true;
                            if saved_bond.as_ref().is_some_and(|b| {
                                b.identity.match_identity(&conn.raw().peer_identity())
                            }) && let Some(table) = server.get_cccd_table(conn.raw())
                            {
                                if subscriptions_written & 1 == 0 {
                                    report_subscribed = saved_notifications & 1 != 0;
                                }
                                if subscriptions_written & 2 == 0 {
                                    boot_subscribed = saved_notifications & 2 != 0;
                                }
                                if subscriptions_written & 4 == 0 {
                                    mouse_subscribed = saved_notifications & 4 != 0;
                                }
                                let mut entries = *table.inner();
                                for (handle, value) in &mut entries {
                                    if Some(*handle) == server.keyboard.input.cccd_handle {
                                        value.set_notify(report_subscribed);
                                    } else if Some(*handle)
                                        == server.keyboard.boot_input.cccd_handle
                                    {
                                        value.set_notify(boot_subscribed);
                                    } else if Some(*handle)
                                        == server.keyboard.mouse_input.cccd_handle
                                    {
                                        value.set_notify(mouse_subscribed);
                                    }
                                }
                                server.set_cccd_table(conn.raw(), CccdTable::new(entries));
                            }
                        }
                        let notifications = u8::from(report_subscribed)
                            | (u8::from(boot_subscribed) << 1)
                            | (u8::from(mouse_subscribed) << 2);
                        if encrypted
                            && notifications != saved_notifications
                            && let Some(bond) = saved_bond
                                .as_ref()
                                .filter(|b| b.identity.match_identity(&conn.raw().peer_identity()))
                        {
                            match bonds.save(bond, notifications) {
                                Ok(()) => saved_notifications = notifications,
                                Err(_) => {
                                    println!("HID subscription save failed");
                                    break 'session;
                                }
                            }
                        }
                        link.keyboard.set_ready(
                            encrypted
                                && !suspended
                                && link.keyboard.pairing_code().is_none()
                                && if boot_protocol {
                                    boot_subscribed
                                } else {
                                    report_subscribed
                                },
                        );
                        link.mouse.set_ready(
                            encrypted
                                && !suspended
                                && !boot_protocol
                                && mouse_subscribed
                                && link.keyboard.pairing_code().is_none(),
                        );
                        // Key reports take priority over audio. Every tap includes
                        // its release; a stalled notification disconnects instead
                        // of leaving an uncertain held key on the host.
                        if link.keyboard.ready()
                            && embassy_time::Instant::now() >= next_key_report
                            && let Some(report) = link.keyboard.pop()
                        {
                            let input = if boot_protocol {
                                &server.keyboard.boot_input
                            } else {
                                &server.keyboard.input
                            };
                            match select(
                                input.notify(&conn, &report),
                                embassy_time::Timer::after_millis(100),
                            )
                            .await
                            {
                                Either::First(Ok(())) => (),
                                _ => break 'session,
                            }
                            next_key_report = embassy_time::Instant::now()
                                + embassy_time::Duration::from_millis(12);
                        }
                        if link.mouse.ready()
                            && embassy_time::Instant::now() >= next_mouse_report
                            && let Some(report) = link.mouse.pop()
                        {
                            match select(
                                server.keyboard.mouse_input.notify(&conn, &report),
                                embassy_time::Timer::after_millis(100),
                            )
                            .await
                            {
                                Either::First(Ok(())) => (),
                                // A lost click release must not leave a held button.
                                _ => break 'session,
                            }
                            next_mouse_report = embassy_time::Instant::now()
                                + embassy_time::Duration::from_millis(12);
                        }
                        let mtu = conn.raw().att_mtu();
                        let mtu_ok = mtu as usize >= adpcm::FRAME_BYTES + 3;
                        if link.subscribed() && !mtu_ok && !mtu_warned {
                            mtu_warned = true;
                            println!(
                                "att mtu {} too small for {} byte frames",
                                mtu,
                                adpcm::FRAME_BYTES
                            );
                        }
                        let streaming = encrypted && link.subscribed() && link.armed() && mtu_ok;
                        link.set_link_state(if streaming {
                            LinkState::Streaming
                        } else {
                            LinkState::Connected
                        });
                        let status = status_bytes(link);
                        if status != last_status {
                            let _ = server.set(&server.mic.status, &status);
                            last_status = status;
                        }
                        if streaming {
                            let mut frame = [0u8; adpcm::FRAME_BYTES];
                            if link.pop_frame(&mut frame) {
                                let notify = server.mic.audio.notify(&conn, &frame);
                                match select(notify, embassy_time::Timer::after_millis(8)).await {
                                    Either::First(Ok(())) => (),
                                    Either::First(Err(e)) => {
                                        println!("notify error {:?}", e);
                                        break 'session;
                                    }
                                    // Congested link: drop this frame and let
                                    // the queue overflow policy shed load.
                                    Either::Second(()) => (),
                                }
                            }
                        }
                    }
                }
            }
        }
    };

    match select(runner.run(), serve).await {
        Either::First(r) => println!("ble host stopped {:?}", r),
        Either::Second(_) => println!("serve stopped"),
    }
    loop {
        embassy_time::Timer::after_millis(1000).await;
    }
}

fn flush_settings(bonds: &mut BondStore, link: &MicLink) {
    if let Some(settings) = link.take_settings_save() {
        let bytes = settings.to_bytes();
        if let Err(e) = bonds.save_device_settings(&bytes) {
            println!("device settings save failed {:?}", e);
        } else {
            println!(
                "device settings saved light={} sleep={}s",
                settings.brightness, settings.sleep_secs
            );
        }
    }
}

async fn wait_settings_save(link: &MicLink) {
    while !link.has_settings_save() {
        embassy_time::Timer::after_millis(200).await;
    }
}
