pub fn reader(
    adc: esp_hal::peripherals::ADC1<'static>,
    pin: esp_hal::peripherals::GPIO0<'static>,
) -> impl FnMut() -> Option<u16> {
    use esp_hal::analog::adc::{Adc, AdcCalCurve, AdcConfig, Attenuation};
    let mut cfg = AdcConfig::new();
    let mut pin = cfg.enable_pin_with_cal::<_, AdcCalCurve<_>>(pin, Attenuation::_11dB);
    let mut adc = Adc::new(adc, cfg);
    move || nb::block!(adc.read_oneshot(&mut pin)).ok()
}
