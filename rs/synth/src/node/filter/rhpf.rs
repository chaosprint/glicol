use crate::{Buffer, Input, Message, Node};
use hashbrown::HashMap;
#[derive(Debug, Clone)]
pub struct ResonantHighPassFilter {
    cutoff: f32,
    q: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
    sr: usize,
    input_order: Vec<usize>,
}

impl Default for ResonantHighPassFilter {
    fn default() -> Self {
        Self::new()
    }
}

impl ResonantHighPassFilter {
    pub fn new() -> Self {
        Self {
            cutoff: 20.,
            q: 1.0,
            x1: 0.,
            x2: 0.,
            y1: 0.,
            y2: 0.,
            sr: 44100,
            input_order: vec![],
        }
    }
    pub fn cutoff(self, cutoff: f32) -> Self {
        Self { cutoff, ..self }
    }

    pub fn q(self, q: f32) -> Self {
        Self { q, ..self }
    }

    pub fn sr(self, sr: usize) -> Self {
        Self { sr, ..self }
    }
}

impl<const N: usize> Node<N> for ResonantHighPassFilter {
    fn process(&mut self, inputs: &mut HashMap<usize, Input<N>>, output: &mut [Buffer<N>]) {
        // println!("\n\ninputs[1] \n\n {:?}\n\n", inputs[1].buffers());
        match inputs.len() {
            1 => {
                let main_input = inputs.values_mut().next().unwrap();
                let theta_c = 2.0 * std::f32::consts::PI * self.cutoff / self.sr as f32;
                let d = 1.0 / self.q;
                let beta = 0.5 * (1.0 - d * theta_c.sin() / 2.0) / (1.0 + d * theta_c.sin() / 2.0);
                let gama = (0.5 + beta) * theta_c.cos();
                let a0 = (0.5 + beta + gama) / 2.0;
                let a1 = -0.5 - beta - gama;
                let a2 = (0.5 + beta + gama) / 2.0;
                let b1 = -2.0 * gama;
                let b2 = 2.0 * beta;
                for (out, x0) in output[0].iter_mut().zip(main_input.buffers()[0].iter()) {
                    let y = a0 * *x0 + a1 * self.x1 + a2 * self.x2 - b1 * self.y1 - b2 * self.y2;
                    *out = y;
                    self.x2 = self.x1;
                    self.x1 = *x0;
                    self.y2 = self.y1;
                    self.y1 = y;
                }
            }
            2 => {
                let main_input = &inputs[&self.input_order[0]]; // can panic if there is no id
                let ref_input = &inputs[&self.input_order[1]]; // can panic if there is no id

                let theta_c =
                    2.0 * std::f32::consts::PI * ref_input.buffers()[0][0] / self.sr as f32;
                let d = 1.0 / self.q;
                let beta = 0.5 * (1.0 - d * theta_c.sin() / 2.0) / (1.0 + d * theta_c.sin() / 2.0);
                let gama = (0.5 + beta) * theta_c.cos();
                let a0 = (0.5 + beta + gama) / 2.0;
                let a1 = -0.5 - beta - gama;
                let a2 = (0.5 + beta + gama) / 2.0;
                let b1 = -2.0 * gama;
                let b2 = 2.0 * beta;

                for (out, x0) in output[0].iter_mut().zip(main_input.buffers()[0].iter()) {
                    let y = a0 * *x0 + a1 * self.x1 + a2 * self.x2 - b1 * self.y1 - b2 * self.y2;
                    *out = y;
                    self.x2 = self.x1;
                    self.x1 = *x0;
                    self.y2 = self.y1;
                    self.y1 = y;
                }
            }
            _ => (),
        }
    }

    fn send_msg(&mut self, info: Message) {
        match info {
            Message::SetToNumber(pos, value) => match pos {
                0 => self.cutoff = value,
                1 => self.q = value,
                _ => {}
            },
            Message::Index(i) => self.input_order.push(i),
            Message::IndexOrder(pos, index) => self.input_order.insert(pos, index),

            Message::ResetOrder => {
                self.input_order.clear();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rhpf_rejects_dc_and_passes_nyquist() {
        let mut hpf = ResonantHighPassFilter::new().sr(44100).cutoff(200.0).q(0.707);

        // Constant DC input must decay toward 0 without blowing up
        let dc_buf = [Buffer::<128>::from([1.0; 128])];
        let mut out = [Buffer::<128>::SILENT];
        for _ in 0..200 {
            let mut inputs = HashMap::new();
            inputs.insert(0, Input::new(&dc_buf, 1));
            hpf.process(&mut inputs, &mut out);
            for &s in out[0].iter() {
                assert!(s.is_finite() && s.abs() < 2.0, "HPF blew up on DC: {s}");
            }
        }
        assert!(
            out[0][127].abs() < 1e-3,
            "HPF should reject DC, got {}",
            out[0][127]
        );

        // Alternating +1/-1 (Nyquist) should pass at ~unity gain
        let mut hpf_nyq = ResonantHighPassFilter::new().sr(44100).cutoff(200.0).q(0.707);
        let mut alt = [0.0f32; 128];
        for (i, s) in alt.iter_mut().enumerate() {
            *s = if i % 2 == 0 { 1.0 } else { -1.0 };
        }
        let nyq_buf = [Buffer::<128>::from(alt)];
        for _ in 0..20 {
            let mut inputs = HashMap::new();
            inputs.insert(0, Input::new(&nyq_buf, 1));
            hpf_nyq.process(&mut inputs, &mut out);
        }
        assert!(
            (out[0][126] - 1.0).abs() < 1e-2 && (out[0][127] + 1.0).abs() < 1e-2,
            "HPF should pass Nyquist at unity gain, got {}, {}",
            out[0][126],
            out[0][127]
        );
    }

    #[test]
    fn rhpf_modulated_cutoff_rejects_dc() {
        let mut hpf = ResonantHighPassFilter::new().sr(44100).q(0.707);
        <ResonantHighPassFilter as Node<128>>::send_msg(&mut hpf, Message::Index(0));
        <ResonantHighPassFilter as Node<128>>::send_msg(&mut hpf, Message::Index(1));

        let dc_buf = [Buffer::<128>::from([1.0; 128])];
        let cut_buf = [Buffer::<128>::from([200.0; 128])];
        let mut out = [Buffer::<128>::SILENT];

        for _ in 0..200 {
            let mut inputs = HashMap::new();
            inputs.insert(0, Input::new(&dc_buf, 1));
            inputs.insert(1, Input::new(&cut_buf, 1));
            hpf.process(&mut inputs, &mut out);
            for &s in out[0].iter() {
                assert!(s.is_finite() && s.abs() < 2.0, "Modulated HPF blew up: {s}");
            }
        }
        assert!(
            out[0][127].abs() < 1e-3,
            "Modulated HPF should reject DC, got {}",
            out[0][127]
        );
    }
}
