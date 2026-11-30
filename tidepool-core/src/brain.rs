//! A tiny recurrent neural network used as each creature's controller.
//!
//! Layout of the flat weight vector:
//!
//! ```text
//!   [ hidden biases (H) ]
//!   [ input -> hidden (I * H, input major) ]
//!   [ hidden -> hidden recurrence (H * H, from major) ]
//!   [ output biases (O) ]
//!   [ hidden -> output (O * H, output major) ]
//! ```
//!
//! The update is the standard Elman recurrence:
//!
//! ```text
//!   h_t = tanh(W_ih x_t + W_hh h_{t-1} + b_h)
//!   y_t = tanh(W_ho h_t + b_o)
//! ```
//!
//! No allocation happens during [`Brain::step`]; the hidden state lives in the
//! brain instance and is serialised with a save file.

pub const INPUTS: usize = 12;
pub const HIDDEN: usize = 8;
pub const OUTPUTS: usize = 3;

const BIAS_H: usize = 0;
const W_IH: usize = BIAS_H + HIDDEN;
const W_HH: usize = W_IH + INPUTS * HIDDEN;
const BIAS_O: usize = W_HH + HIDDEN * HIDDEN;
const W_HO: usize = BIAS_O + OUTPUTS;

pub const WEIGHT_COUNT: usize = W_HO + OUTPUTS * HIDDEN;

pub const INPUT_LABELS: [&str; INPUTS] = [
    "food fwd",
    "food right",
    "food near",
    "prey fwd",
    "prey right",
    "prey near",
    "threat fwd",
    "threat right",
    "threat near",
    "energy",
    "light",
    "depth",
];

pub const OUTPUT_LABELS: [&str; OUTPUTS] = ["turn", "thrust", "attack"];

/// Give a random network the innate reflexes of a founding lineage: hidden
/// unit 0 steers toward food, unit 1 toward prey and unit 2 away from threats.
/// Everything else stays random, and every weight remains free to evolve.
pub fn add_reflexes(weights: &mut [f64], hunter: bool) {
    assert_eq!(weights.len(), WEIGHT_COUNT);
    let mut wire = |input: usize, unit: usize, gain_in: f64, gain_out: f64| {
        for i in 0..INPUTS {
            weights[W_IH + i * HIDDEN + unit] *= 0.2;
        }
        for from in 0..HIDDEN {
            weights[W_HH + from * HIDDEN + unit] *= 0.2;
        }
        weights[BIAS_H + unit] = 0.0;
        weights[W_IH + input * HIDDEN + unit] = gain_in;
        weights[W_HO + unit] = gain_out;
    };
    wire(1, 0, 1.4, if hunter { 0.4 } else { 1.3 });
    wire(4, 1, 1.8, if hunter { 1.7 } else { 0.0 });
    wire(7, 2, 1.6, -1.5);
    weights[BIAS_O] = 0.0;
    weights[BIAS_O + 1] = 0.5;
    weights[BIAS_O + 2] = if hunter { 1.3 } else { -1.0 };
}

pub fn input_weight(weights: &[f64], input: usize, hidden: usize) -> f64 {
    weights[W_IH + input * HIDDEN + hidden]
}

pub fn recurrent_weight(weights: &[f64], from: usize, to: usize) -> f64 {
    weights[W_HH + from * HIDDEN + to]
}

pub fn output_weight(weights: &[f64], output: usize, hidden: usize) -> f64 {
    weights[W_HO + output * HIDDEN + hidden]
}

pub fn output_bias(weights: &[f64], output: usize) -> f64 {
    weights[BIAS_O + output]
}

#[derive(Clone, Debug, PartialEq)]
pub struct Brain {
    hidden: Vec<f64>,
    outputs: Vec<f64>,
}

impl Default for Brain {
    fn default() -> Self {
        Self::new()
    }
}

impl Brain {
    pub fn new() -> Self {
        Self {
            hidden: vec![0.0; HIDDEN],
            outputs: vec![0.0; OUTPUTS],
        }
    }

    pub fn hidden(&self) -> &[f64] {
        &self.hidden
    }

    pub fn outputs(&self) -> &[f64] {
        &self.outputs
    }

    pub fn set_hidden(&mut self, hidden: &[f64]) {
        assert_eq!(hidden.len(), HIDDEN);
        self.hidden.copy_from_slice(hidden);
    }

    pub fn restore(&mut self, hidden: &[f64], outputs: &[f64]) {
        assert_eq!(hidden.len(), HIDDEN);
        assert_eq!(outputs.len(), OUTPUTS);
        self.hidden.copy_from_slice(hidden);
        self.outputs.copy_from_slice(outputs);
    }

    pub fn reset(&mut self) {
        self.hidden.fill(0.0);
        self.outputs.fill(0.0);
    }

    /// Advance the network one tick and return its three outputs.
    pub fn step(&mut self, inputs: &[f64; INPUTS], weights: &[f64]) -> [f64; OUTPUTS] {
        let mut next = [0.0; HIDDEN];
        for (h, slot) in next.iter_mut().enumerate() {
            let mut sum = weights[BIAS_H + h];
            for (i, &input) in inputs.iter().enumerate() {
                sum += weights[W_IH + i * HIDDEN + h] * input;
            }
            for (from, &prev) in self.hidden.iter().enumerate() {
                sum += weights[W_HH + from * HIDDEN + h] * prev;
            }
            *slot = sum.tanh();
        }

        let mut outputs = [0.0; OUTPUTS];
        for (o, slot) in outputs.iter_mut().enumerate() {
            let mut sum = weights[BIAS_O + o];
            for (h, &value) in next.iter().enumerate() {
                sum += weights[W_HO + o * HIDDEN + h] * value;
            }
            *slot = sum.tanh();
        }

        self.hidden.copy_from_slice(&next);
        self.outputs.copy_from_slice(&outputs);
        outputs
    }

    /// Number of weights expected for one brain.
    pub fn weight_count() -> usize {
        WEIGHT_COUNT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zero_weights() -> Vec<f64> {
        vec![0.0; WEIGHT_COUNT]
    }

    #[test]
    fn reflexes_steer_toward_food_and_away_from_threats() {
        let mut rng = crate::rng::Rng::new(8);
        for trial in 0..40 {
            let hunter = trial % 2 == 0;
            let mut weights = vec![0.0; WEIGHT_COUNT];
            for w in &mut weights {
                *w = rng.gaussian(0.0, 0.1);
            }
            add_reflexes(&mut weights, hunter);
            let turn = |input: usize, side: f64| {
                let mut inputs = [0.0; INPUTS];
                inputs[input] = side;
                Brain::new().step(&inputs, &weights)[0]
            };
            let prey_or_food = if hunter { 4 } else { 1 };
            assert!(turn(prey_or_food, 1.0) > turn(prey_or_food, -1.0) + 0.5);
            assert!(turn(7, 1.0) < turn(7, -1.0) - 0.5);
        }
    }

    #[test]
    fn zero_network_has_zero_outputs() {
        let mut brain = Brain::new();
        let weights = zero_weights();
        let outputs = brain.step(&[1.0; INPUTS], &weights);
        assert_eq!(outputs, [0.0; OUTPUTS]);
        assert!(brain.hidden().iter().all(|v| *v == 0.0));
    }

    #[test]
    fn bias_and_weights_match_hand_calculation() {
        let mut weights = zero_weights();
        // Hidden unit 0 is driven by food-forward (input 0) and has bias 0.5.
        weights[BIAS_H] = 0.5;
        weights[W_IH] = 1.0;
        // Output 0 reads hidden unit 0.
        weights[W_HO] = 1.0;

        let mut inputs = [0.0; INPUTS];
        inputs[0] = 1.0;
        let mut brain = Brain::new();
        let outputs = brain.step(&inputs, &weights);

        let h = 1.5_f64.tanh();
        assert!((brain.hidden()[0] - h).abs() < 1e-12);
        assert!((outputs[0] - h.tanh()).abs() < 1e-12);
        // Other units are untouched.
        assert!((brain.hidden()[1]).abs() < 1e-12);
    }

    #[test]
    fn recurrence_uses_previous_hidden_state() {
        let mut weights = zero_weights();
        weights[BIAS_H] = 1.0;
        weights[W_HH] = 1.0;

        let mut brain = Brain::new();
        let inputs = [0.0; INPUTS];

        let h1 = 1.0_f64.tanh();
        brain.step(&inputs, &weights);
        assert!((brain.hidden()[0] - h1).abs() < 1e-12);

        let h2 = (1.0 + h1).tanh();
        brain.step(&inputs, &weights);
        assert!((brain.hidden()[0] - h2).abs() < 1e-12);
    }

    #[test]
    fn step_is_deterministic_and_stateful() {
        let mut a = Brain::new();
        let mut b = Brain::new();
        let weights: Vec<f64> = (0..WEIGHT_COUNT)
            .map(|i| ((i as f64) * 0.137).sin() * 0.5)
            .collect();
        let inputs = [0.25; INPUTS];
        for _ in 0..16 {
            assert_eq!(a.step(&inputs, &weights), b.step(&inputs, &weights));
        }
        assert_eq!(a.hidden(), b.hidden());
        assert!(a.hidden().iter().any(|v| v.abs() > 1e-6));
    }

    #[test]
    fn saved_hidden_state_resumes_equivalence() {
        let weights: Vec<f64> = (0..WEIGHT_COUNT)
            .map(|i| (i as f64 * 0.31).cos() * 0.4)
            .collect();
        let inputs = [0.4; INPUTS];
        let mut a = Brain::new();
        for _ in 0..7 {
            a.step(&inputs, &weights);
        }
        let mut b = Brain::new();
        b.set_hidden(a.hidden());
        assert_eq!(a.step(&inputs, &weights), b.step(&inputs, &weights));
    }

    #[test]
    fn weight_count_arithmetic() {
        assert_eq!(
            WEIGHT_COUNT,
            HIDDEN + INPUTS * HIDDEN + HIDDEN * HIDDEN + OUTPUTS + OUTPUTS * HIDDEN
        );
        assert_eq!(Brain::weight_count(), WEIGHT_COUNT);
    }
}
