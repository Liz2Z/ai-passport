//! ADC three-key sampler on GPIO0 (resistor divider ladder).
use esp_hal::{
    analog::adc::{Adc, AdcCalCurve, AdcConfig, Attenuation},
    peripherals::{ADC1, GPIO0},
};

/// Owned button-voltage reader. One 11 dB attenuated sample per call.
pub struct Reader {
    adc: Adc<'static, ADC1<'static>, esp_hal::Blocking>,
    pin: esp_hal::analog::adc::AdcPin<GPIO0<'static>, ADC1<'static>, AdcCalCurve<ADC1<'static>>>,
}

impl Reader {
    pub fn new(adc: ADC1<'static>, pin: GPIO0<'static>) -> Self {
        let mut config = AdcConfig::new();
        let pin = config.enable_pin_with_cal::<_, AdcCalCurve<_>>(pin, Attenuation::_11dB);
        let adc = Adc::new(adc, config);
        Self { adc, pin }
    }
    /// Latest raw millivolts, or None while a conversion is unavailable.
    pub fn read_mv(&mut self) -> Option<u16> {
        nb::block!(self.adc.read_oneshot(&mut self.pin)).ok()
    }
}
