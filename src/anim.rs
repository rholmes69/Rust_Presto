//! Animation curves: keyframes on one channel (a bone's translate, rotate or scale value)
//! with auto (smooth, overshoot-free), linear or stepped interpolation.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Interp {
    /// Smooth spline through the keys; flat at peaks so it never overshoots.
    #[default]
    Auto,
    Linear,
    /// Hold the value until the next key (blocking pass).
    Step,
}

impl Interp {
    pub const ALL: [Interp; 3] = [Interp::Auto, Interp::Linear, Interp::Step];
    pub fn label(self) -> &'static str {
        match self {
            Interp::Auto => "Smooth",
            Interp::Linear => "Linear",
            Interp::Step => "Step",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key {
    pub frame: f32,
    pub value: f32,
    /// How the curve leaves this key towards the next one.
    #[serde(default)]
    pub interp: Interp,
}

/// Keys closer than this (in frames) are the same key.
const SAME_FRAME: f32 = 0.01;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FCurve {
    pub keys: Vec<Key>,
    /// Repeat the keyed section before and after it (walk cycles, idles).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cycle: bool,
}

impl FCurve {
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub fn key_at(&self, frame: f32) -> Option<usize> {
        self.keys.iter().position(|k| (k.frame - frame).abs() < SAME_FRAME)
    }

    /// Insert a key, or replace the value of the key already on that frame. Returns its index.
    pub fn set_key(&mut self, frame: f32, value: f32) -> usize {
        if let Some(i) = self.key_at(frame) {
            self.keys[i].value = value;
            return i;
        }
        let i = self.keys.partition_point(|k| k.frame < frame);
        // a new key between two keys takes the interpolation of the segment it splits
        let interp = if i > 0 { self.keys[i - 1].interp } else { Interp::Auto };
        self.keys.insert(i, Key { frame, value, interp });
        i
    }

    pub fn remove_key_at(&mut self, frame: f32) -> bool {
        match self.key_at(frame) {
            Some(i) => {
                self.keys.remove(i);
                true
            }
            None => false,
        }
    }

    /// Move key `i` (keeps the list sorted; refuses to land on another key). Returns its new index.
    pub fn move_key(&mut self, i: usize, frame: f32, value: f32) -> usize {
        if i >= self.keys.len() {
            return i;
        }
        let clash = self.keys.iter().enumerate().any(|(j, k)| j != i && (k.frame - frame).abs() < SAME_FRAME);
        let mut k = self.keys.remove(i);
        if !clash {
            k.frame = frame;
        }
        k.value = value;
        let j = self.keys.partition_point(|x| x.frame < k.frame);
        self.keys.insert(j, k);
        j
    }

    /// Slope (value per frame) used at key `i` for smooth curves.
    fn slope(&self, i: usize) -> f32 {
        let n = self.keys.len();
        if i == 0 || i + 1 >= n {
            return 0.0; // ease in/out at the ends
        }
        let (a, b, c) = (self.keys[i - 1], self.keys[i], self.keys[i + 1]);
        let d0 = (b.value - a.value) / (b.frame - a.frame).max(1e-4);
        let d1 = (c.value - b.value) / (c.frame - b.frame).max(1e-4);
        if d0 * d1 <= 0.0 {
            return 0.0; // a peak or a valley: flat, so the curve can't overshoot
        }
        let m = (c.value - a.value) / (c.frame - a.frame).max(1e-4);
        // Fritsch-Carlson limit keeps every segment monotone
        let lim = 3.0 * d0.abs().min(d1.abs());
        m.clamp(-lim, lim)
    }

    pub fn eval(&self, frame: f32) -> Option<f32> {
        let keys = &self.keys;
        let first = keys.first()?;
        let last = keys.last()?;
        let period = last.frame - first.frame;
        let frame = if self.cycle && period > 0.5 { first.frame + (frame - first.frame).rem_euclid(period) } else { frame };
        if frame <= first.frame {
            return Some(first.value);
        }
        if frame >= last.frame {
            return Some(last.value);
        }
        let i = keys.partition_point(|k| k.frame <= frame) - 1;
        let (k0, k1) = (keys[i], keys[i + 1]);
        let h = (k1.frame - k0.frame).max(1e-4);
        let t = (frame - k0.frame) / h;
        Some(match k0.interp {
            Interp::Step => k0.value,
            Interp::Linear => k0.value + (k1.value - k0.value) * t,
            Interp::Auto => {
                let (m0, m1) = (self.slope(i), self.slope(i + 1));
                let t2 = t * t;
                let t3 = t2 * t;
                (2.0 * t3 - 3.0 * t2 + 1.0) * k0.value
                    + (t3 - 2.0 * t2 + t) * h * m0
                    + (-2.0 * t3 + 3.0 * t2) * k1.value
                    + (t3 - t2) * h * m1
            }
        })
    }

    /// (min, max) of the curve between its first and last key, sampled.
    pub fn value_range(&self) -> Option<(f32, f32)> {
        let (a, b) = (self.keys.first()?.frame, self.keys.last()?.frame);
        let mut lo = f32::INFINITY;
        let mut hi = f32::NEG_INFINITY;
        let n = ((b - a) * 2.0).ceil().max(1.0) as usize;
        for s in 0..=n {
            let v = self.eval(a + (b - a) * s as f32 / n as f32).unwrap_or(0.0);
            lo = lo.min(v);
            hi = hi.max(v);
        }
        Some((lo, hi))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(pts: &[(f32, f32)]) -> FCurve {
        let mut c = FCurve::default();
        for (f, v) in pts {
            c.set_key(*f, *v);
        }
        c
    }

    #[test]
    fn hits_keys_and_holds_outside() {
        let c = curve(&[(10.0, 5.0), (1.0, 0.0), (20.0, 0.0)]);
        assert_eq!(c.keys.iter().map(|k| k.frame).collect::<Vec<_>>(), vec![1.0, 10.0, 20.0]);
        for (f, v) in [(1.0, 0.0), (10.0, 5.0), (20.0, 0.0), (-5.0, 0.0), (99.0, 0.0)] {
            assert!((c.eval(f).unwrap() - v).abs() < 1e-5, "{f}");
        }
        assert_eq!(FCurve::default().eval(3.0), None);
    }

    #[test]
    fn smooth_curves_do_not_overshoot() {
        // a bounce: up, down, and a plateau
        let c = curve(&[(0.0, 0.0), (10.0, 60.0), (20.0, 0.0), (30.0, 0.0), (40.0, 30.0), (41.0, 31.0)]);
        let (lo, hi) = c.value_range().unwrap();
        assert!(lo >= -1e-4 && hi <= 60.0 + 1e-4, "{lo}..{hi}");
        // the hold between equal keys stays flat
        for f in 20..=30 {
            assert!(c.eval(f as f32).unwrap().abs() < 1e-4);
        }
        // smooth: eases out of the first key (linear would be 15 at frame 2.5)
        assert!((c.eval(2.5).unwrap() - 15.0).abs() > 1.0);
    }

    #[test]
    fn cycles_repeat_the_keyed_section() {
        let mut c = curve(&[(1.0, 0.0), (11.0, 10.0), (21.0, 0.0)]);
        assert_eq!(c.eval(31.0), Some(0.0));
        c.cycle = true;
        assert!((c.eval(31.0).unwrap() - 10.0).abs() < 1e-4, "frame 31 = frame 11");
        assert!((c.eval(-9.0).unwrap() - 10.0).abs() < 1e-4, "before the first key too");
        assert_eq!(c.eval(21.0), Some(0.0));
    }

    #[test]
    fn linear_step_and_editing() {
        let mut c = curve(&[(0.0, 0.0), (10.0, 10.0)]);
        c.keys[0].interp = Interp::Linear;
        assert!((c.eval(2.5).unwrap() - 2.5).abs() < 1e-5);
        c.keys[0].interp = Interp::Step;
        assert_eq!(c.eval(9.9).unwrap(), 0.0);
        // replacing a key keeps one key per frame
        c.set_key(10.0, 4.0);
        assert_eq!(c.keys.len(), 2);
        assert_eq!(c.keys[1].value, 4.0);
        // moving past another key re-sorts; landing on a key is refused
        c.set_key(5.0, 1.0);
        let i = c.move_key(1, 12.0, 2.0);
        assert_eq!((i, c.keys[i].frame), (2, 12.0));
        let i = c.move_key(0, 10.0, 7.0);
        assert_eq!(c.keys[i].frame, 0.0, "refused to land on frame 10");
        assert!(c.remove_key_at(12.0) && !c.remove_key_at(12.0));
    }
}
