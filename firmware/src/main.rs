#![no_std]
#![no_main]
esp_bootloader_esp_idf::esp_app_desc!();

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    esp_println::println!("fatal: {}", info);
    loop {
        core::hint::spin_loop()
    }
}

/// Heap for the radio controller and the BLE host. The mic runtime never
/// allocates from it directly.
#[esp_rtos::main]
async fn main(_spawner: embassy_executor::Spawner) {
    esp_alloc::heap_allocator!(size: 96 * 1024);
    let p =
        esp_hal::init(esp_hal::Config::default().with_cpu_clock(esp_hal::clock::CpuClock::max()));
    let link = ai_passport::mic::MicLink::new();
    passport_bsp::run(
        p,
        ai_passport::MicApp::new(&link),
        async |connector, flash| ai_passport::ble_mic::serve(connector, flash, &link).await,
    )
    .await
}
