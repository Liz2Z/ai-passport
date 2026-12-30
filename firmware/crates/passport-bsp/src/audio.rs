// ES8311 fixed-rate Rust adaptation of Espressif esp-bsp/components/es8311.
// Copyright 2015-2026 Espressif Systems (Shanghai) CO LTD. Apache-2.0.
use embedded_hal::{delay::DelayNs, i2c::I2c};
use passport_core::FRAMES;
const ADDR: u8 = 0x18;
const BYTES: usize = 4 * FRAMES;

/// Start with the DAC silent. Call after the I2S clocks are running.
pub fn init<B: I2c>(bus: &mut B, delay: &mut impl DelayNs) -> Result<(), B::Error> {
    bus.write(ADDR, &[0, 0x1f])?;
    delay.delay_ms(20);
    for pair in [
        [0, 0],
        [0, 0x80],
        [0x32, 0],
        // External 4.096 MHz MCLK, slave mode, 16-bit Philips I2S.
        [1, 0x3f],
        [2, 0],
        [3, 0x10],
        [4, 0x10],
        [5, 0],
        [6, 3],
        [7, 0],
        [8, 0xff],
        [9, 0x0c],
        [10, 0x0c],
        [0x0d, 1],
        [0x0e, 2],
        [0x12, 0],
        [0x13, 0x10],
        [0x1c, 0x6a],
        [0x37, 8],
        [0x44, 0x08], // no_dac_ref: mono capture must carry the ADC
        [0x17, 0xbf],
        [0x15, 0x40],
        [0x16, 5], // 30 dB microphone gain (Espressif esp-adf)
        [0x45, 0],
        [0x14, 0x1a],
    ] {
        bus.write(ADDR, &pair)?;
    }
    Ok(())
}
/// Put ES8311 into lowest-power hardware sleep (mute, power down analog blocks,
/// gate internal clocks, clear CSM_ON with reset bits). Call [`init`] after
/// restarting I2S clocks to wake the codec.
#[cfg(target_os = "none")]
pub fn sleep<B: I2c>(bus: &mut B) -> Result<(), B::Error> {
    for pair in [
        [0x32, 0x00],
        [0x17, 0x00],
        [0x0e, 0xff],
        [0x12, 0x02],
        [0x13, 0x00],
        [0x14, 0x00],
        [0x0d, 0xfa],
        [0x15, 0x00],
        [0x37, 0x08],
        [0x45, 0x01],
        [0x01, 0x00],
        [0x00, 0x1f],
    ] {
        bus.write(ADDR, &pair)?;
    }
    Ok(())
}
/// Clamp the DAC to 0 dB at 100%.
pub fn volume<B: I2c>(bus: &mut B, percent: u8) -> Result<(), B::Error> {
    bus.write(ADDR, &[0x32, (percent.min(100) as u16 * 0xbf / 100) as u8])
}
fn stereo(pcm: &[i16; FRAMES]) -> [u8; BYTES] {
    let mut bytes = [0; BYTES];
    for (sample, frame) in pcm.iter().zip(bytes.chunks_exact_mut(4)) {
        let [lo, hi] = sample.to_le_bytes();
        frame.copy_from_slice(&[lo, hi, lo, hi]);
    }
    bytes
}
fn mono(bytes: &[u8]) -> [i16; FRAMES] {
    core::array::from_fn(|i| i16::from_le_bytes([bytes[i * 4], bytes[i * 4 + 1]]))
}
#[cfg(target_os = "none")]
pub mod stream {
    use super::*;
    use esp_hal::{
        Blocking,
        dma::{DmaError, DmaTransferRxCircular, DmaTransferTxCircular},
        i2s::master::{Channels, Config, DataFormat, I2s, I2sRx, I2sTx},
        peripherals::*,
        time::Rate,
    };
    use passport_core::{Application, RATE};
    // esp-hal 1.0 splits this circular buffer into three equal descriptors.
    const RING: usize = BYTES * 3;
    pub struct Audio<'a> {
        tx: DmaTransferTxCircular<'a, I2sTx<'static, Blocking>>,
        rx: DmaTransferRxCircular<'a, I2sRx<'static, Blocking>>,
        scratch: [u8; RING],
    }
    impl Audio<'_> {
        /// Pump both directions frequently. Output starts as silence.
        pub fn poll(&mut self, app: &mut impl Application, online: bool) -> Result<(), DmaError> {
            if self.rx.available()? > 0 {
                let count = self.rx.pop(&mut self.scratch)?;
                for chunk in self.scratch[..count].chunks_exact(BYTES) {
                    if online {
                        app.capture(&mono(chunk));
                    }
                }
            }
            for _ in 0..3 {
                if self.tx.available()? < BYTES {
                    break;
                }
                let mut pcm = [0; FRAMES];
                if online {
                    app.render(&mut pcm);
                }
                if self.tx.push(&stereo(&pcm))? != BYTES {
                    return Err(DmaError::BufferTooSmall);
                }
            }
            Ok(())
        }
    }
    pub type Pins = (
        GPIO6<'static>,
        GPIO5<'static>,
        GPIO3<'static>,
        GPIO2<'static>,
        GPIO4<'static>,
    );
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum Control {
        Active,
        Sleep,
        Restart,
    }
    // TX supplies BCLK/WS. RX must follow that same WS edge, not start
    // an independent frame counter before TX starts (ESP-IDF full duplex).
    fn share_clocks() {
        let regs = I2S0::regs();
        regs.tx_conf()
            .modify(|_, w| w.sig_loopback().set_bit().tx_update().clear_bit());
        regs.rx_conf()
            .modify(|_, w| w.rx_slave_mod().set_bit().rx_update().clear_bit());
        regs.tx_conf().modify(|_, w| w.tx_update().set_bit());
        regs.rx_conf().modify(|_, w| w.rx_update().set_bit());
    }
    fn clocks_enable(on: bool) {
        let regs = I2S0::regs();
        if on {
            regs.tx_clkm_conf()
                .modify(|_, w| w.clk_en().set_bit().tx_clk_active().set_bit());
            regs.rx_clkm_conf()
                .modify(|_, w| w.rx_clk_active().set_bit());
            share_clocks();
        } else {
            regs.tx_conf().modify(|_, w| w.tx_start().clear_bit());
            regs.rx_conf().modify(|_, w| w.rx_start().clear_bit());
            regs.rx_clkm_conf()
                .modify(|_, w| w.rx_clk_active().clear_bit());
            regs.tx_clkm_conf()
                .modify(|_, w| w.tx_clk_active().clear_bit().clk_en().clear_bit());
        }
    }
    pub fn run(
        port: I2S0<'static>,
        dma: DMA_CH0<'static>,
        (mclk, bclk, ws, dout, din): Pins,
        mut work: impl FnMut(Option<&mut Audio<'_>>) -> Control,
    ) -> ! {
        let (rb, rd, tb, td) = esp_hal::dma_circular_buffers!(RING);
        let i2s = I2s::new(
            port,
            dma,
            Config::new_tdm_philips()
                .with_sample_rate(Rate::from_hz(RATE))
                .with_data_format(DataFormat::Data16Channel16)
                .with_channels(Channels::STEREO),
        )
        .expect("invalid I2S clock configuration")
        .with_mclk(mclk);
        let mut tx = i2s
            .i2s_tx
            .with_bclk(bclk)
            .with_ws(ws)
            .with_dout(dout)
            .build(td);
        let mut rx = i2s.i2s_rx.with_din(din).build(rd);
        // Share TX bit and word clocks with RX, as in the local Gezi C3 driver.
        share_clocks();
        clocks_enable(false);
        // A failed transfer must be dropped before its buffers can be rearmed.
        // Continue servicing the application during restart backoff.
        let mut retry = passport_core::health::Retry::default();
        let now = || {
            esp_hal::time::Instant::now()
                .duration_since_epoch()
                .as_millis()
        };
        loop {
            if work(None) != Control::Active {
                continue;
            }
            clocks_enable(true);
            tb.fill(0);
            let start = now();
            let mut slept = false;
            match rx.read_dma_circular(rb) {
                Ok(rx) => match tx.write_dma_circular(tb) {
                    Ok(tx) => {
                        let mut audio = Audio {
                            rx,
                            tx,
                            scratch: [0; RING],
                        };
                        loop {
                            match work(Some(&mut audio)) {
                                Control::Active => (),
                                Control::Sleep => {
                                    slept = true;
                                    break;
                                }
                                Control::Restart => break,
                            }
                        }
                    }
                    Err(e) => esp_println::println!("audio tx start {:?}", e),
                },
                Err(e) => esp_println::println!("audio rx start {:?}", e),
            }
            clocks_enable(false);
            if slept {
                retry.success();
                continue;
            }
            if now() - start > 5000 {
                retry.success();
            }
            retry.failed(now());
            while !retry.ready(now()) {
                if work(None) == Control::Sleep {
                    retry.success();
                    break;
                }
            }
        }
    }
    /// Async twin of [`run`] for the BLE runtime. `work` performs one
    /// synchronous service pass and reports whether to stay active, sleep, or
    /// restart DMA; pacing happens here so no borrow spans an await and the
    /// audio drivers never leave this frame.
    pub async fn drive<F>(
        port: I2S0<'static>,
        dma: DMA_CH0<'static>,
        (mclk, bclk, ws, dout, din): Pins,
        mut work: F,
    ) -> !
    where
        F: FnMut(Option<&mut Audio<'_>>) -> Control,
    {
        let (rb, rd, tb, td) = esp_hal::dma_circular_buffers!(RING);
        let i2s = I2s::new(
            port,
            dma,
            Config::new_tdm_philips()
                .with_sample_rate(Rate::from_hz(RATE))
                .with_data_format(DataFormat::Data16Channel16)
                .with_channels(Channels::STEREO),
        )
        .expect("invalid I2S clock configuration")
        .with_mclk(mclk);
        let mut tx = i2s
            .i2s_tx
            .with_bclk(bclk)
            .with_ws(ws)
            .with_dout(dout)
            .build(td);
        let mut rx = i2s.i2s_rx.with_din(din).build(rd);
        share_clocks();
        clocks_enable(false);
        let mut retry = passport_core::health::Retry::default();
        let now = || {
            esp_hal::time::Instant::now()
                .duration_since_epoch()
                .as_millis()
        };
        loop {
            if work(None) != Control::Active {
                embassy_time::Timer::after_millis(1).await;
                continue;
            }
            clocks_enable(true);
            tb.fill(0);
            let start = now();
            let mut slept = false;
            match rx.read_dma_circular(rb) {
                Ok(rx) => match tx.write_dma_circular(tb) {
                    Ok(tx) => {
                        let mut audio = Audio {
                            rx,
                            tx,
                            scratch: [0; RING],
                        };
                        loop {
                            match work(Some(&mut audio)) {
                                Control::Active => embassy_time::Timer::after_millis(1).await,
                                Control::Sleep => {
                                    slept = true;
                                    break;
                                }
                                Control::Restart => break,
                            }
                        }
                    }
                    Err(e) => esp_println::println!("audio tx start {:?}", e),
                },
                Err(e) => esp_println::println!("audio rx start {:?}", e),
            }
            clocks_enable(false);
            if slept {
                retry.success();
                embassy_time::Timer::after_millis(1).await;
                continue;
            }
            if now() - start > 5000 {
                retry.success();
            }
            retry.failed(now());
            while !retry.ready(now()) {
                let control = work(None);
                embassy_time::Timer::after_millis(5).await;
                if control == Control::Sleep {
                    retry.success();
                    break;
                }
            }
        }
    }
}
#[test]
fn pcm_roundtrip() {
    let pcm = core::array::from_fn(|i| i as i16 - 80);
    let bytes = stereo(&pcm);
    assert_eq!(bytes[..4], [176, 255, 176, 255]);
    assert_eq!(mono(&bytes), pcm);
}
