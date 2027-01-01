//! Voices over the rest of the sound of a film.

/// What raises the voices over the rest of a sound, whose channels libmpv names
/// so, and brings the loud scenes closer to the others.
pub fn raise(layout: &str) -> String {
    let voices = if layout == "mono" {
        "aformat=sample_fmts=fltp,"
    } else if layout.starts_with("6.1") || layout.starts_with("7.") {
        "aformat=sample_fmts=fltp:channel_layouts=7.1,\
         pan=7.1|FL=0.7*FL|FR=0.7*FR|FC=1.4*FC|LFE=0.6*LFE|BL=0.6*BL|BR=0.6*BR|SL=0.6*SL|SR=0.6*SR,"
    } else if layout.starts_with("5.") || ["3.0", "3.1", "4.0", "4.1"].contains(&layout) {
        "aformat=sample_fmts=fltp:channel_layouts=5.1,\
         pan=5.1|FL=0.7*FL|FR=0.7*FR|FC=1.4*FC|LFE=0.6*LFE|BL=0.6*BL|BR=0.6*BR,"
    } else {
        // Without a channel at the centre, the voices are what the two sides
        // share.
        "aformat=sample_fmts=fltp:channel_layouts=stereo,dialoguenhance=enhance=1,\
         aformat=channel_layouts=stereo,"
    };
    format!(
        "{voices}acompressor=threshold=-30dB:ratio=3:link=maximum:attack=10:release=300:makeup=4dB,\
         alimiter=limit=0.9:level=false"
    )
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    /// How loud a sound is, in decibels, once it went through the filter.
    fn loudness(channels: &str, filter: &str) -> Result<f64, Box<dyn std::error::Error>> {
        let played = Command::new("ffmpeg")
            .args(["-loglevel", "error", "-f", "lavfi", "-i"])
            .arg(format!("aevalsrc={channels}:duration=3,{filter}"))
            // What the filter does at first is left out.
            .args(["-ss", "1", "-f", "f32le", "-ac", "2", "-"])
            .output()?;
        if !played.status.success() {
            return Err(String::from_utf8_lossy(&played.stderr).into());
        }
        let samples = played.stdout.as_chunks::<4>().0.iter();
        let samples: Vec<f64> = samples.map(|it| f32::from_le_bytes(*it).into()).collect();
        let power = samples.iter().map(|sample| sample * sample).sum::<f64>();
        #[expect(clippy::cast_precision_loss)]
        let mean = power / samples.len() as f64;
        Ok(10.0 * mean.log10())
    }

    #[test]
    fn clear_voices_are_louder_and_the_rest_is_not() -> Result<(), Box<dyn std::error::Error>> {
        let (voice, noise) = ("0.02*sin(2*PI*600*t)", "0.7*sin(2*PI*90*t)");
        for (layout, voices, noises) in [
            ("mono", "V", "N"),
            ("stereo", "V|V", "N|0"),
            ("2.1", "V|V|0", "N|0|0"),
            ("quad", "V|V|0|0", "N|0|0|0"),
            ("5.1(side)", "0|0|V|0|0|0", "N|0|0|0|0|0"),
            ("6.1", "0|0|V|0|0|0|0", "N|0|0|0|0|0|0"),
            ("7.1", "0|0|V|0|0|0|0|0", "N|0|0|0|0|0|0|0"),
        ] {
            let filter = raise(layout);
            let change = |channels: &str| {
                let channels = channels.replace('V', voice).replace('N', noise);
                let source = format!("'{channels}':channel_layout={layout}");
                Ok::<_, Box<dyn std::error::Error>>(
                    loudness(&source, &filter)? - loudness(&source, "anull")?,
                )
            };
            let (voices, noises) = (change(voices)?, change(noises)?);
            assert!(voices > 3.0, "{layout}: the voices change by {voices} dB");
            assert!(noises < -12.0, "{layout}: the noises change by {noises} dB");
        }
        Ok(())
    }
}
