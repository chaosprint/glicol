use crate::{Buffer, Input, Message, Node};
use hashbrown::HashMap;
#[derive(Debug, Clone)]
pub struct ResonantLowPassFilter {
    // events: Vec<(f32, f32)>,
    pattern: Vec<(f32, f32)>,
    span: f32,
    bpm: f32,
    sr: usize,
    cutoff: f32,
    q: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
    step: usize,
    input_order: Vec<usize>,
}

impl Default for ResonantLowPassFilter {
    fn default() -> Self {
        Self::new()
    }
}

impl ResonantLowPassFilter {
    pub fn new() -> Self {
        Self {
            // events: vec![],
            pattern: vec![],
            span: 1.,
            bpm: 120.,
            sr: 44100,
            step: 0,
            cutoff: 20.,
            q: 1.0,
            x1: 0.,
            x2: 0.,
            y1: 0.,
            y2: 0.,
            input_order: vec![],
        }
    }

    // pub fn events(self, events: Vec<(f32, f32)>) -> Self {
    //     Self {events, ..self}
    // }

    pub fn pattern(self, pattern: Vec<(f32, f32)>) -> Self {
        Self { pattern, ..self }
    }

    pub fn span(self, span: f32) -> Self {
        Self { span, ..self }
    }

    pub fn bpm(self, bpm: f32) -> Self {
        Self { bpm, ..self }
    }

    pub fn sr(self, sr: usize) -> Self {
        Self { sr, ..self }
    }

    pub fn cutoff(self, cutoff: f32) -> Self {
        Self { cutoff, ..self }
    }

    pub fn q(self, q: f32) -> Self {
        Self { q, ..self }
    }
}

impl<const N: usize> Node<N> for ResonantLowPassFilter {
    fn process(&mut self, inputs: &mut HashMap<usize, Input<N>>, output: &mut [Buffer<N>]) {
        // println!("inputs {:?} self.input_order {:?}", inputs, self.input_order);
        let d = 1.0 / self.q;
        match inputs.len() {
            1 => {
                let cycle_dur = 60. / self.bpm * 4.;
                let bar_dur = cycle_dur * self.span * self.sr as f32;

                // for event in &self.events {
                //     if (self.step % (bar_dur as usize)) == ((event.1 * cycle_dur * self.sr as f32) as usize) {
                //         self.cutoff = event.0
                //     }
                // }
                let main_input = inputs.values_mut().next().unwrap();
                for (out, x0) in output[0].iter_mut().zip(main_input.buffers()[0].iter()) {
                    for event in &self.pattern {
                        if (self.step % (bar_dur as usize))
                            == ((event.1 * cycle_dur * self.sr as f32) as usize)
                        {
                            self.cutoff = event.0
                        }
                    }

                    let theta_c = 2.0 * std::f32::consts::PI * self.cutoff / self.sr as f32;
                    let beta =
                        0.5 * (1.0 - d * theta_c.sin() / 2.0) / (1.0 + d * theta_c.sin() / 2.0);
                    let gama = (0.5 + beta) * theta_c.cos();
                    let a0 = (0.5 + beta - gama) / 2.0;
                    let a1 = 0.5 + beta - gama;
                    let a2 = (0.5 + beta - gama) / 2.0;
                    let b1 = -2.0 * gama;
                    let b2 = 2.0 * beta;

                    let y = a0 * *x0 + a1 * self.x1 + a2 * self.x2 - b1 * self.y1 - b2 * self.y2;

                    *out = y;
                    self.x2 = self.x1;
                    self.x1 = *x0;
                    self.y2 = self.y1;
                    self.y1 = y;
                    self.step += 1;
                }
            }
            2 => {
                let main_input = &inputs[&self.input_order[0]]; // can panic if there is no id
                let ref_input = &inputs[&self.input_order[1]]; // can panic if there is no id

                let theta_c =
                    2.0 * std::f32::consts::PI * ref_input.buffers()[0][0] / self.sr as f32;
                let beta = 0.5 * (1.0 - d * theta_c.sin() / 2.0) / (1.0 + d * theta_c.sin() / 2.0);
                let gama = (0.5 + beta) * theta_c.cos();
                let a0 = (0.5 + beta - gama) / 2.0;
                let a1 = 0.5 + beta - gama;
                let a2 = (0.5 + beta - gama) / 2.0;
                let b1 = -2.0 * gama;
                let b2 = 2.0 * beta;

                for (out, x0) in output[0].iter_mut().zip(main_input.buffers()[0].iter()) {
                    let y = a0 * *x0 + a1 * self.x1 + a2 * self.x2 - b1 * self.y1 - b2 * self.y2;
                    *out = y;
                    self.x2 = self.x1;
                    self.x1 = *x0;
                    self.y2 = self.y1;
                    self.y1 = y;
                    self.step += 1;
                }
            }
            _ => (),
        }
    }

    fn send_msg(&mut self, info: Message) {
        match info {
            Message::SetPattern(p, span) => {
                self.pattern = p;
                self.span = span;
            }
            Message::SetToNumber(pos, value) => match pos {
                0 => self.cutoff = value,
                1 => self.q = value,
                _ => {}
            },
            Message::Index(i) => {
                // println!("got index without order {}", i);
                self.input_order.push(i)
            }
            Message::IndexOrder(pos, index) => {
                // println!("got index order {}", index);
                self.input_order.insert(pos, index)
            }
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
    fn rlpf_passes_dc_at_unity_and_rejects_nyquist() {
        let mut lpf = ResonantLowPassFilter::new().sr(44100).cutoff(1000.0).q(0.707);

        // Constant DC input should settle to unity (1.0)
        let dc_buf = [Buffer::<128>::from([1.0; 128])];
        let mut out = [Buffer::<128>::SILENT];
        for _ in 0..100 {
            let mut inputs = HashMap::new();
            inputs.insert(0, Input::new(&dc_buf, 1));
            lpf.process(&mut inputs, &mut out);
        }
        assert!(
            (out[0][127] - 1.0).abs() < 1e-3,
            "LPF should pass DC at unity gain, got {}",
            out[0][127]
        );

        // Alternating +1/-1 (Nyquist) should be rejected toward 0.0
        let mut lpf_nyq = ResonantLowPassFilter::new().sr(44100).cutoff(1000.0).q(0.707);
        let mut alt = [0.0f32; 128];
        for (i, s) in alt.iter_mut().enumerate() {
            *s = if i % 2 == 0 { 1.0 } else { -1.0 };
        }
        let nyq_buf = [Buffer::<128>::from(alt)];
        for _ in 0..100 {
            let mut inputs = HashMap::new();
            inputs.insert(0, Input::new(&nyq_buf, 1));
            lpf_nyq.process(&mut inputs, &mut out);
        }
        assert!(
            out[0][127].abs() < 1e-3,
            "LPF should reject Nyquist, got {}",
            out[0][127]
        );
    }

    #[test]
    fn rlpf_modulated_cutoff_passes_dc_at_unity() {
        let mut lpf = ResonantLowPassFilter::new().sr(44100).q(0.707);
        <ResonantLowPassFilter as Node<128>>::send_msg(&mut lpf, Message::Index(0));
        <ResonantLowPassFilter as Node<128>>::send_msg(&mut lpf, Message::Index(1));

        let dc_buf = [Buffer::<128>::from([1.0; 128])];
        let cut_buf = [Buffer::<128>::from([1000.0; 128])];
        let mut out = [Buffer::<128>::SILENT];

        for _ in 0..100 {
            let mut inputs = HashMap::new();
            inputs.insert(0, Input::new(&dc_buf, 1));
            inputs.insert(1, Input::new(&cut_buf, 1));
            lpf.process(&mut inputs, &mut out);
        }
        assert!(
            (out[0][127] - 1.0).abs() < 1e-3,
            "Modulated LPF should pass DC at unity gain, got {}",
            out[0][127]
        );
    }
}
