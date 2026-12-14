//! The time of the frames (`layout.frame_times`): how many in a second,
//! and the processor time they took, to measure VYRON as it is used.

/// A second of frames, summed up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Second {
    /// Frames drawn in it.
    pub frames: usize,
    /// Half the frames took less, in milliseconds.
    pub p50: f32,
    /// 95 frames in 100 took less, in milliseconds.
    pub p95: f32,
    /// The longest frame, in milliseconds.
    pub max: f32,
}

/// The frames of the second under way, and the last second that had some.
#[derive(Debug, Default)]
pub struct FrameTimes {
    /// When the second under way began, in seconds.
    start: Option<f64>,
    /// The time of its frames, in milliseconds.
    times: Vec<f32>,
    /// The last second that had frames.
    pub last: Option<Second>,
}

impl FrameTimes {
    /// A frame at `now` (seconds) that took `cpu` seconds of processor,
    /// drawing included. Gives the second just ended, once a frame comes
    /// after it: a second without frames gives nothing.
    pub fn note(&mut self, now: f64, cpu: f32) -> Option<Second> {
        let start = *self.start.get_or_insert(now);
        let mut ended = None;
        if now - start >= 1.0 {
            ended = summary(&mut self.times);
            if ended.is_some() {
                self.last = ended;
            }
            self.start = Some(now);
        }
        self.times.push(cpu.max(0.0) * 1000.0);
        ended
    }
}

/// The frames of a second, summed up; it is emptied.
fn summary(times: &mut Vec<f32>) -> Option<Second> {
    if times.is_empty() {
        return None;
    }
    times.sort_by(f32::total_cmp);
    let at = |p: f32| {
        // The nearest rank: the smallest time with at least `p` of the
        // frames at or below it.
        let rank = ((p * times.len() as f32).ceil() as usize).clamp(1, times.len());
        times[rank - 1]
    };
    let second = Second {
        frames: times.len(),
        p50: at(0.5),
        p95: at(0.95),
        max: times[times.len() - 1],
    };
    times.clear();
    Some(second)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_of_frames_gives_their_number_and_their_middle_and_slow_times() {
        let mut f = FrameTimes::default();
        // 100 frames in the first second: 1 to 100 ms.
        for i in 0..100 {
            assert_eq!(f.note(f64::from(i) * 0.009, (i + 1) as f32 / 1000.0), None);
        }
        // The next second begins: the first is summed up.
        let second = f.note(1.0, 0.002).unwrap();
        assert_eq!(second.frames, 100);
        assert!((second.p50 - 50.0).abs() < 0.01, "{second:?}");
        assert!((second.p95 - 95.0).abs() < 0.01, "{second:?}");
        assert!((second.max - 100.0).abs() < 0.01, "{second:?}");
        assert_eq!(f.last, Some(second));
    }

    #[test]
    fn a_long_rest_ends_the_second_without_a_second_of_nothing() {
        let mut f = FrameTimes::default();
        f.note(0.0, 0.004);
        f.note(0.5, 0.006);
        // Nothing drawn for a minute: one second with 2 frames, then on.
        let second = f.note(60.0, 0.010).unwrap();
        assert_eq!(second.frames, 2);
        assert!((second.p50 - 4.0).abs() < 0.01);
        assert!((second.p95 - 6.0).abs() < 0.01);
        // The frame after the rest begins the next second.
        assert_eq!(f.note(60.2, 0.001), None);
        let next = f.note(61.0, 0.001).unwrap();
        assert_eq!(next.frames, 2);
        assert!((next.max - 10.0).abs() < 0.01);
    }
}
