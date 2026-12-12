use glicol_synth::{
    filter::{ResonantHighPassFilter, ResonantLowPassFilter},
    oscillator::SawOsc,
    signal::ConstSig,
    AudioContextBuilder, Node,
};

const SR: usize = 44100;

/// Runs `source >> filter` for `secs` seconds, returning every output sample.
fn render_secs(
    source: impl Node<128> + Send + 'static,
    filter: impl Node<128> + Send + 'static,
    secs: usize,
) -> Vec<f32> {
    let mut context = AudioContextBuilder::<128>::new().sr(SR).channels(1).build();
    let a = context.add_mono_node(source);
    let b = context.add_mono_node(filter);
    context.chain(vec![a, b, context.destination]);
    (0..(SR / 128) * secs)
        .flat_map(|_| context.next_block()[0].to_vec())
        .collect()
}

/// Runs `source >> filter` for one second and returns every output sample.
fn render(
    source: impl Node<128> + Send + 'static,
    filter: impl Node<128> + Send + 'static,
) -> Vec<f32> {
    render_secs(source, filter, 1)
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |m, x| m.max(x.abs()))
}

#[test]
fn highpass_rejects_dc() {
    let out = render(
        ConstSig::new(1.0),
        ResonantHighPassFilter::new().cutoff(90.0).q(1.0),
    );
    let tail = &out[out.len() - 4410..];
    assert!(peak(tail) < 1e-3, "DC leaks through hpf: {}", peak(tail));
}

#[test]
fn highpass_stays_bounded_on_low_saw() {
    let out = render(
        SawOsc::new().freq(65.0),
        ResonantHighPassFilter::new().cutoff(90.0).q(1.0),
    );
    assert!(peak(&out) < 2.0, "hpf output peak {}", peak(&out));
}

#[test]
fn extreme_cutoffs_stay_finite_and_bounded() {
    // Regression for #179: cutoff <= 0 or >= Nyquist wrapped theta_c past
    // pi, putting the poles outside the unit circle (output blew up to
    // inf/NaN within a block for e.g. -100 Hz or 1e9 Hz at q = 1.0).
    for cutoff in [0.0, -100.0, 22050.0, 44100.0, 441000.0, 1e9] {
        let out = render(
            ConstSig::new(1.0),
            ResonantLowPassFilter::new().cutoff(cutoff).q(1.0),
        );
        assert!(
            out.iter().all(|x| x.is_finite()) && peak(&out) < 2.0,
            "lpf cutoff {cutoff} not finite/bounded: peak {}",
            peak(&out)
        );
        let out = render(
            ConstSig::new(1.0),
            ResonantHighPassFilter::new().cutoff(cutoff).q(1.0),
        );
        assert!(
            out.iter().all(|x| x.is_finite()) && peak(&out) < 2.0,
            "hpf cutoff {cutoff} not finite/bounded: peak {}",
            peak(&out)
        );
    }
}

#[test]
fn lowpass_at_nyquist_stays_bounded_at_low_q() {
    // #179 endpoint regression: clamping cutoff to exactly Nyquist puts
    // the poles on the unit circle (z = -1); at q = 0.1 a saw-driven lp
    // blew past peak 170 within 1 s and went non-finite before 10 s.
    // A DC input hides this (growth factor at DC is ~1), so drive a saw.
    for cutoff in [22050.0, 44100.0, 1e9] {
        let out = render_secs(
            SawOsc::new().freq(110.0),
            ResonantLowPassFilter::new().cutoff(cutoff).q(0.1),
            10,
        );
        assert!(
            out.iter().all(|x| x.is_finite()) && peak(&out) < 2.0,
            "lpf saw q=0.1 cutoff {cutoff} not finite/bounded: peak {}",
            peak(&out)
        );
    }
}

#[test]
fn lowpass_passes_dc_at_unity() {
    let out = render(
        ConstSig::new(1.0),
        ResonantLowPassFilter::new().cutoff(1000.0).q(1.0),
    );
    let last = *out.last().unwrap();
    assert!((last - 1.0).abs() < 1e-3, "lpf DC gain {last}");
}
