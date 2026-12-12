//! The saved radio volume is authoritative when playback resumes or reuses a track.
use rodio::Sink;

pub fn apply(sink: &Sink, volume: u8) {
    sink.set_volume(f32::from(volume.min(100)) / 100.0);
}

pub fn resume(sink: &Sink, volume: u8) {
    apply(sink, volume);
    sink.play();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;

    #[test]
    fn reentering_the_car_restores_saved_gain_before_resuming_the_same_track() {
        let (sink, mut output) = Sink::new_idle();
        let saved = 20_u8;
        apply(&sink, saved);
        sink.append(SamplesBuffer::new(1, 1000, vec![1.0_f32; 1000]));
        assert!((output.next().unwrap() - 0.2).abs() < 1e-6);
        sink.pause();
        for _ in 0..10 { output.next(); }
        // Model an output voice returning to its default gain while playback
        // is stopped. The user's saved step remains 20 percent.
        sink.set_volume(1.0);
        resume(&sink, saved);
        let samples: Vec<f32> = output.by_ref().take(30).collect();
        assert!(samples.iter().all(|sample| *sample <= 0.2 + 1e-6));
        assert!(samples[10..].iter().all(|sample| (*sample - 0.2).abs() < 1e-6));
        assert!((sink.volume() - 0.2).abs() < 1e-6);
        let next_step = saved.saturating_sub(5);
        apply(&sink, next_step);
        assert!((sink.volume() - 0.15).abs() < 1e-6);
    }

    #[test]
    fn a_replacement_output_sink_uses_the_saved_step_and_mute_stays_silent() {
        for saved in [0_u8, 15, 35, 100] {
            let (sink, mut output) = Sink::new_idle();
            assert_eq!(sink.volume(), 1.0);
            apply(&sink, saved);
            sink.append(SamplesBuffer::new(1, 1000, vec![1.0_f32; 50]));
            resume(&sink, saved);
            let expected = f32::from(saved) / 100.0;
            assert!((output.next().unwrap() - expected).abs() < 1e-6);
        }
    }
}
