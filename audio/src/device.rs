//! Playing the sound on the computer's speakers or headphones, through
//! cpal (ALSA or PipeWire on Linux, WASAPI on Windows, Core Audio on macOS).

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};

use crate::{link, Controller, Engine, Player};

/// The sound playing. Dropping it stops the sound.
pub struct Output {
    _stream: cpal::Stream,
    /// The device's samples a second.
    pub rate: u32,
    /// The device's name, if it has one.
    pub name: String,
}

/// Opens the default output and plays an engine made for its rate.
pub fn start(make: impl FnOnce(u32) -> Engine) -> Result<(Output, Controller), String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "no sound output found".to_string())?;
    let name = device.name().unwrap_or_default();
    let supported = device.default_output_config().map_err(|e| e.to_string())?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let rate = config.sample_rate.0;
    let (ctl, player) = link(make(rate));
    let stream = match format {
        SampleFormat::F32 => build::<f32>(&device, &config, player),
        SampleFormat::I16 => build::<i16>(&device, &config, player),
        SampleFormat::U16 => build::<u16>(&device, &config, player),
        SampleFormat::I32 => build::<i32>(&device, &config, player),
        other => return Err(format!("sound output format {other} not supported")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((
        Output {
            _stream: stream,
            rate,
            name,
        },
        ctl,
    ))
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mut player: Player,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels as usize;
    // Room for a large device buffer, made now so the sound thread never
    // allocates.
    let mut stereo = vec![0.0f32; 8192 * 2];
    device
        .build_output_stream(
            config,
            move |out: &mut [T], _| {
                for chunk in out.chunks_mut(channels * 8192) {
                    let frames = chunk.len() / channels;
                    let buf = &mut stereo[..frames * 2];
                    player.render(buf);
                    for (f, frame) in chunk.chunks_mut(channels).enumerate() {
                        let (l, r) = (buf[2 * f], buf[2 * f + 1]);
                        match frame.len() {
                            1 => frame[0] = T::from_sample((l + r) * 0.5),
                            _ => {
                                frame[0] = T::from_sample(l);
                                frame[1] = T::from_sample(r);
                                for x in frame[2..].iter_mut() {
                                    *x = T::from_sample(0.0f32);
                                }
                            }
                        }
                    }
                }
            },
            |e| eprintln!("sound output: {e}"),
            None,
        )
        .map_err(|e| e.to_string())
}
