//! Fused EP317 transformer shared by DirectML and the parallel CPU path.
//! Only DirectML uses float16, and only inside the two residual branches.
use super::{Attribute, Export, FEATURES, FRAMES, Graph, Network, Node, Result, Value, Weight};
use prost::Message;

const HEADS: usize = 8;
const DIM: usize = FEATURES / HEADS;
const FLOAT: usize = 1;
const HALF: usize = 10;

#[derive(Message)]
struct Opset {
    #[prost(string, tag = "1")]
    domain: String,
    #[prost(int64, tag = "2")]
    version: i64,
}

impl Graph {
    fn emit(&mut self, op: &str, inputs: &[&str], out: &str, attributes: Vec<Attribute>) {
        let domain = match op {
            "MultiHeadAttention" | "Gelu" => "com.microsoft",
            _ => "",
        };
        self.nodes.push(
            Node {
                inputs: inputs.iter().map(|s| s.to_string()).collect(),
                outputs: vec![out.into()],
                op: op.into(),
                domain: domain.into(),
                attributes,
            }
            .encode_to_vec()
            .into(),
        );
    }

    fn op(&mut self, op: &str, inputs: &[&str], out: &str) {
        self.emit(op, inputs, out, vec![]);
    }

    fn cast(&mut self, x: &str, y: &str, to: usize) {
        self.emit("Cast", &[x], y, vec![Attribute::int("to", to)]);
    }

    fn integers(&mut self, name: &str, values: &[i64]) {
        self.weights.push(Weight {
            name: name.into(),
            dims: vec![values.len() as i64],
            kind: 7,
            raw: values
                .iter()
                .flat_map(|x| x.to_le_bytes())
                .collect::<Vec<_>>()
                .into(),
        });
    }

    pub(super) fn slices(&mut self, x: &str, outputs: &[&str], size: i64) {
        let axis = format!("{x}_axis");
        self.integers(&axis, &[2]);
        let mut start = format!("{x}_start");
        self.integers(&start, &[0]);
        for (i, &out) in outputs.iter().enumerate() {
            let end = format!("{out}_end");
            self.integers(&end, &[(i as i64 + 1) * size]);
            self.op("Slice", &[x, &start, &end, &axis], out);
            start = end;
        }
    }

    fn normalize(&mut self, input: &str, gamma: &str, out: &str, precision: usize) {
        let norm = format!("{out}_norm");
        let length = format!("{out}_length");
        let factor = format!("{out}_factor");
        let scaled = format!("{out}_scaled");
        let full = format!("{out}_full");
        self.op("ReduceL2", &[input, "last"], &norm);
        self.op("Clip", &[&norm, "epsilon"], &length);
        // Divide once per vector instead of once per feature. Clamping
        // before division also keeps silent frames finite.
        self.op("Div", &["scale", &length], &factor);
        self.op("Mul", &[input, &factor], &scaled);
        self.op("Mul", &[&scaled, gamma], &full);
        self.cast(&full, out, precision);
    }

    // Keep [batch, position, head, feature] throughout. Swapping adjacent
    // features and negating the even sine coefficients rotates each pair.
    fn rotate(&mut self, x: &str, out: &str) {
        let heads = format!("{x}_heads");
        let swap = format!("{x}_swap");
        let cos = format!("{x}_cos");
        let sin = format!("{x}_sin");
        let sum = format!("{x}_sum");
        self.op("Reshape", &[x, "heads"], &heads);
        self.emit(
            "Gather",
            &[&heads, "swap"],
            &swap,
            vec![Attribute::int("axis", 3)],
        );
        self.op("Mul", &[&heads, "cos"], &cos);
        self.op("Mul", &[&swap, "sin"], &sin);
        self.op("Add", &[&cos, &sin], &sum);
        self.op("Reshape", &[&sum, "flat"], out);
    }
}

impl Export {
    pub(super) fn fused(
        &self,
        axis: usize,
        batch: usize,
        width: usize,
        tiled: bool,
    ) -> Result<Vec<u8>> {
        let precision = if tiled { HALF } else { FLOAT };
        let shape = [batch as i64, width as i64, FEATURES as i64];
        let mut g = Graph {
            name: "EP317".into(),
            inputs: vec![Value::float("x", &shape)],
            outputs: vec![Value::float("y", &shape)],
            ..Default::default()
        };
        // Same first-use order as parameters(), for both attention axes.
        let names = [
            "attention_gamma",
            "qkv_w",
            "gate_w",
            "gate_b",
            "out_w",
            "ff_gamma",
            "up_w",
            "up_b",
            "down_w",
            "down_b",
        ];
        let mut parameters = self.weights(self.block(axis)?).filter(|w| w.parameter());
        for name in names {
            let w = parameters.next().ok_or("Missing EP317 parameter")?;
            if precision == FLOAT || name.ends_with("_gamma") {
                g.inputs.push(Value::float(name, &w.dims));
            } else {
                let full = format!("{name}_full");
                g.inputs.push(Value::float(&full, &w.dims));
                g.cast(&full, name, HALF);
            }
        }
        if parameters.next().is_some() {
            return Err("Unexpected EP317 parameter".into());
        }
        let [b, t, d] = shape;
        g.integers("last", &[-1]);
        g.integers("flat", &shape);
        g.integers("heads", &[b, t, HEADS as i64, DIM as i64]);
        g.integers("gates", &[b, t, HEADS as i64, 1]);
        g.integers("swap", &(0..DIM as i64).map(|i| i ^ 1).collect::<Vec<_>>());
        for (name, value) in [("scale", (d as f32).sqrt()), ("epsilon", 1e-12)] {
            g.weights.push(Weight {
                name: name.into(),
                dims: vec![],
                kind: 1,
                raw: value.to_le_bytes().to_vec().into(),
            });
        }
        for (name, sine) in [("cos", false), ("sin", true)] {
            let full = format!("{name}_full");
            g.weights.push(Weight {
                name: full.clone(),
                dims: vec![t, 1, DIM as i64],
                kind: 1,
                raw: self.rotary_table(width, sine)?.into(),
            });
            g.cast(&full, name, precision);
        }

        g.normalize("x", "attention_gamma", "a", precision);
        g.op("MatMul", &["a", "qkv_w"], "qkv");
        g.slices("qkv", &["q", "k", "v"], d);
        g.rotate("q", "query");
        g.rotate("k", "key");
        g.emit(
            "MultiHeadAttention",
            &["query", "key", "v"],
            "attention",
            vec![Attribute::int("num_heads", HEADS)],
        );
        g.op("Reshape", &["attention", "heads"], "per_head");
        g.op("MatMul", &["a", "gate_w"], "logits");
        g.op("Add", &["logits", "gate_b"], "biased");
        g.op("Sigmoid", &["biased"], "prob");
        g.op("Reshape", &["prob", "gates"], "gate");
        g.op("Mul", &["per_head", "gate"], "gated");
        g.op("Reshape", &["gated", "flat"], "merged");
        g.op("MatMul", &["merged", "out_w"], "projection");
        g.cast("projection", "delta", FLOAT);
        g.op("Add", &["delta", "x"], "residual");
        g.normalize("residual", "ff_gamma", "ff", precision);
        g.op("MatMul", &["ff", "up_w"], "up");
        g.op("Add", &["up", "up_b"], "hidden");
        g.op("Gelu", &["hidden"], "activated");
        g.op("MatMul", &["activated", "down_w"], "down");
        g.op("Add", &["down", "down_b"], "branch");
        g.cast("branch", "update", FLOAT);
        g.op("Add", &["update", "residual"], "y");
        if tiled {
            g.tile_transformer(batch, width);
        }
        let mut opsets = self.net.opsets.clone();
        opsets.push(
            Opset {
                domain: "com.microsoft".into(),
                version: 1,
            }
            .encode_to_vec()
            .into(),
        );
        Ok(Network {
            version: self.net.version,
            graph: g,
            opsets,
        }
        .encode_to_vec())
    }

    // The time block stores angles, while the frequency block stores
    // expanded sine/cosine tables. Fold the sign into the table once.
    fn rotary_table(&self, width: usize, sine: bool) -> Result<Vec<u8>> {
        let (key, repeat) = match (width, sine) {
            (FRAMES, _) => ("einsum", 2),
            (_, true) => ("sin_2", 1),
            (_, false) => ("cos_2", 1),
        };
        let w = self.weights.get(key).ok_or("Missing EP317 rotary table")?;
        if w.raw.len() * repeat != width * DIM * 4 {
            return Err("Invalid EP317 rotary table".into());
        }
        let mut raw = Vec::with_capacity(width * DIM * 4);
        for (i, &bytes) in w.raw.as_chunks::<4>().0.iter().enumerate() {
            let mut value = f32::from_le_bytes(bytes);
            if width == FRAMES {
                value = if sine { value.sin() } else { value.cos() };
            }
            for j in 0..repeat {
                let negate = sine && (i * repeat + j).is_multiple_of(2);
                raw.extend(if negate { -value } else { value }.to_le_bytes());
            }
        }
        Ok(raw)
    }
}
