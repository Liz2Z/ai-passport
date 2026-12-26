#![no_std]
#![no_main]
use esp_hal::{clock::CpuClock, main};
esp_bootloader_esp_idf::esp_app_desc!();

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    esp_println::println!("fatal: {}", info);
    loop {
        core::hint::spin_loop()
    }
}

#[main]
fn main() -> ! {
    let p = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    passport_bsp::run(p, ai_passport::Diagnostics::default())
}
