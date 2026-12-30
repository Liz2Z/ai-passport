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
use crate::mic::{LinkState, MicLink};
use embassy_futures::select::{Either, select};
use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use esp_println::println;
use passport_bsp::ble::Connector;
use passport_core::adpcm;
use trouble_host::prelude::*;

const CONNECTIONS_MAX: usize = 1;
const L2CAP_CHANNELS_MAX: usize = 2;
/// Advertised device name; the Mac receiver scans for it.
pub const NAME: &str = "Passport Mic";

#[gatt_server(connections_max = CONNECTIONS_MAX, mutex_type = NoopRawMutex, attribute_table_size = 32)]
struct MicServer {
    #[gatt_service(uuid = "8c1f0001-2a0c-4d9a-bc7f-a1b2c3d4e5f0")]
    mic: MicService,
}

#[gatt_service(uuid = "8c1f0001-2a0c-4d9a-bc7f-a1b2c3d4e5f0")]
struct MicService {
    /// 20 ms IMA ADPCM frames (166 bytes) with sequence numbers. Notify-only:
    /// no audio can be pulled by a host that has not subscribed.
    #[characteristic(uuid = "8c1f0002-2a0c-4d9a-bc7f-a1b2c3d4e5f0", value = [0; 166], notify)]
    audio: [u8; 166],
    /// Write 0 to stop the stream remotely. Starting stays behind the OK key.
    #[characteristic(uuid = "8c1f0003-2a0c-4d9a-bc7f-a1b2c3d4e5f0", value = 0, write)]
    control: u8,
    /// [state, armed, dropped u32 LE, seq u16 LE]; state: 0 advertising,
    /// 1 connected, 2 streaming.
    #[characteristic(uuid = "8c1f0004-2a0c-4d9a-bc7f-a1b2c3d4e5f0", value = [0; 8], read)]
    status: [u8; 8],
}

fn status_bytes(link: &MicLink) -> [u8; 8] {
    let state = match link.state() {
        LinkState::Advertising => 0u8,
        LinkState::Connected => 1,
        LinkState::Streaming => 2,
    };
    let mut value = [0u8; 8];
    value[0] = state;
    value[1] = u8::from(link.armed());
    value[2..6].copy_from_slice(&link.dropped().to_le_bytes());
    value[6..8].copy_from_slice(&link.seq().to_le_bytes());
    value
}

/// HCI controller handle: the board hands over the raw connector, the host
/// stack sizing (command slots) is a product decision.
type Hci<'d> = ExternalController<Connector<'d>, 10>;

/// Product transport entry: host stack, GATT table, advertise/session loop.
/// Drives the HCI runner alongside the session; never returns.
pub async fn serve(connector: Connector<'_>, link: &MicLink) -> ! {
    let hci: Hci = ExternalController::new(connector);
    let address = passport_bsp::ble::random_static_address();
    let mut resources: HostResources<DefaultPacketPool, CONNECTIONS_MAX, L2CAP_CHANNELS_MAX> =
        HostResources::new();
    let stack = trouble_host::new(hci, &mut resources).set_random_address(Address::random(address));
    let Host {
        mut peripheral,
        mut runner,
        ..
    } = stack.build();
    let server = MicServer::new_with_config(GapConfig::Peripheral(PeripheralConfig {
        name: NAME,
        appearance: &appearance::UNKNOWN,
    }))
    .expect("gatt table");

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
            let conn = match acceptor.accept().await {
                Ok(conn) => conn,
                Err(e) => {
                    println!("accept error {:?}", e);
                    continue;
                }
            };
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
            let mut last_status = [u8::MAX; 8];
            let mut mtu_warned = false;
            'session: loop {
                let pump = embassy_time::Timer::after_millis(4);
                match select(conn.next(), pump).await {
                    Either::First(GattConnectionEvent::Disconnected { reason }) => {
                        println!("ble disconnected {:?}", reason);
                        break 'session;
                    }
                    Either::First(GattConnectionEvent::Gatt {
                        event: GattEvent::Write(write),
                    }) => {
                        let handle = write.handle();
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
                            let cmd = write.value(&server.mic.control).unwrap_or(1);
                            if cmd == 0 {
                                link.set_armed(false);
                                link.clear_queue();
                                println!("remote stop");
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
                        let streaming = link.subscribed() && link.armed() && mtu_ok;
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
                                match select(notify, embassy_time::Timer::after_millis(500)).await {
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
