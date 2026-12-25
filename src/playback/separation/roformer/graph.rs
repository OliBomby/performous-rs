//! Extract four graphs from the checksum-pinned EP317 export. All twelve
//! transformer pairs have the same topology. Expose their learned parameters
//! as inputs so they can reuse a single session per attention axis.
use super::{BANDS, FEATURES, FRAMES, Layout, Result};
mod fused;
mod tiles;
use ort::value::Tensor;
use prost::{Message, bytes::Bytes};
use std::collections::{HashMap, HashSet};
use std::path::Path;
pub(super) use tiles::{BAND_GROUPS, FRAME_GROUPS};

// Keep the serialized ONNX nodes and constant tensors as slices of the
// original bytes, preserving their attributes without a full ONNX parser.
#[derive(Message)]
struct Network {
    #[prost(int64, tag = "1")]
    version: i64,
    #[prost(message, required, tag = "7")]
    graph: Graph,
    #[prost(bytes = "bytes", repeated, tag = "8")]
    opsets: Vec<Bytes>,
}

#[derive(Message)]
struct Graph {
    #[prost(bytes = "bytes", repeated, tag = "1")]
    nodes: Vec<Bytes>,
    #[prost(string, tag = "2")]
    name: String,
    #[prost(message, repeated, tag = "5")]
    weights: Vec<Weight>,
    #[prost(message, repeated, tag = "11")]
    inputs: Vec<Value>,
    #[prost(message, repeated, tag = "12")]
    outputs: Vec<Value>,
}

#[derive(Message)]
struct Node {
    #[prost(string, repeated, tag = "1")]
    inputs: Vec<String>,
    #[prost(string, repeated, tag = "2")]
    outputs: Vec<String>,
    #[prost(string, tag = "4")]
    op: String,
    #[prost(message, repeated, tag = "5")]
    attributes: Vec<Attribute>,
    #[prost(string, tag = "7")]
    domain: String,
}

#[derive(Message)]
struct Attribute {
    #[prost(string, tag = "1")]
    name: String,
    #[prost(int64, optional, tag = "3")]
    integer: Option<i64>,
    #[prost(int64, repeated, tag = "8")]
    integers: Vec<i64>,
    #[prost(int32, tag = "20")]
    kind: i32,
}

impl Attribute {
    fn int(name: &str, value: usize) -> Self {
        Self {
            name: name.into(),
            integer: Some(value as i64),
            integers: vec![],
            kind: 2,
        }
    }
}

#[derive(Message, Clone)]
struct Weight {
    #[prost(int64, repeated, tag = "1")]
    dims: Vec<i64>,
    #[prost(int32, tag = "2")]
    kind: i32,
    #[prost(string, tag = "8")]
    name: String,
    #[prost(bytes = "bytes", tag = "9")]
    raw: Bytes,
}

#[derive(Message, Clone)]
struct Value {
    #[prost(string, tag = "1")]
    name: String,
    #[prost(message, required, tag = "2")]
    ty: Type,
}

#[derive(Message, Clone)]
struct Type {
    #[prost(message, required, tag = "1")]
    tensor: TensorType,
}

#[derive(Message, Clone)]
struct TensorType {
    #[prost(int32, tag = "1")]
    element: i32,
    #[prost(message, required, tag = "2")]
    shape: Shape,
}

#[derive(Message, Clone)]
struct Shape {
    #[prost(message, repeated, tag = "1")]
    dims: Vec<Dim>,
}

#[derive(Message, Clone)]
struct Dim {
    #[prost(int64, tag = "1")]
    size: i64,
}

impl Value {
    fn float(name: &str, dims: &[i64]) -> Self {
        let dims = dims.iter().map(|&size| Dim { size }).collect();
        Self {
            name: name.into(),
            ty: Type {
                tensor: TensorType {
                    element: 1,
                    shape: Shape { dims },
                },
            },
        }
    }
}

pub(super) struct Export {
    net: Network,
    nodes: Vec<Node>,
    producers: HashMap<String, usize>,
    weights: HashMap<String, Weight>,
}

impl Export {
    pub(super) fn read(path: &Path) -> Result<Self> {
        let mut net = Network::decode(Bytes::from(std::fs::read(path)?))?;
        let nodes = net
            .graph
            .nodes
            .iter()
            .map(|b| Node::decode(b.clone()))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let producers = nodes
            .iter()
            .enumerate()
            .flat_map(|(i, n)| n.outputs.iter().map(move |name| (name.clone(), i)))
            .collect();
        let mut weights = HashMap::new();
        for w in net.graph.weights.drain(..) {
            weights.insert(w.name.clone(), w);
        }
        Ok(Self {
            net,
            nodes,
            producers,
            weights,
        })
    }

    fn range(&self, input: &str, output: &str) -> Result<std::ops::Range<usize>> {
        let index = |name| {
            self.producers
                .get(name)
                .map(|i| i + 1)
                .ok_or("Missing EP317 boundary")
        };
        let start = if input == "input" { 0 } else { index(input)? };
        Ok(start..index(output)?)
    }

    fn weights(&self, range: std::ops::Range<usize>) -> impl Iterator<Item = &Weight> {
        let mut seen = HashSet::new();
        self.nodes[range]
            .iter()
            .flat_map(|n| &n.inputs)
            .filter_map(|name| self.weights.get(name))
            .filter(move |w| seen.insert(&w.name))
    }

    fn encode(&self, graph: Graph) -> Vec<u8> {
        Network {
            version: self.net.version,
            graph,
            opsets: self.net.opsets.clone(),
        }
        .encode_to_vec()
    }

    pub(super) fn encoder(&self, tiled: bool) -> Result<Vec<u8>> {
        let range = self.range("input", "view")?;
        let mut graph = Graph {
            name: "encoder".into(),
            nodes: self.net.graph.nodes[range.clone()].to_vec(),
            inputs: self.net.graph.inputs.clone(),
            outputs: vec![Value::float(
                "view",
                &[BANDS as i64, FRAMES as i64, FEATURES as i64],
            )],
            weights: self.weights(range).cloned().collect(),
        };
        if tiled {
            graph.tile_encoder();
        }
        Ok(self.encode(graph))
    }

    pub(super) fn decoder(&self, tiled: bool) -> Result<Vec<u8>> {
        let range = self.range("add_143", "output")?;
        let mut graph = Graph {
            name: "decoder".into(),
            nodes: self.net.graph.nodes[range.clone()].to_vec(),
            inputs: vec![Value::float(
                "add_143",
                &[FRAMES as i64, BANDS as i64, FEATURES as i64],
            )],
            outputs: self.net.graph.outputs.clone(),
            weights: self.weights(range.clone()).cloned().collect(),
        };
        if tiled {
            // DirectML can return the wrong halves of the decoder's GLU
            // even when the preceding linear projection is accurate. Slice
            // each band's [1, frames, 2 * channels] tensor explicitly.
            let original = std::mem::take(&mut graph.nodes);
            for (node, bytes) in self.nodes[range].iter().zip(original) {
                if node.op != "Split" {
                    graph.nodes.push(bytes);
                    continue;
                }
                let [input] = node.inputs.as_slice() else {
                    return Err("Unexpected EP317 gate input".into());
                };
                let [signal, gate] = node.outputs.as_slice() else {
                    return Err("Unexpected EP317 gate outputs".into());
                };
                let width = self
                    .producers
                    .get(input)
                    .and_then(|&i| self.nodes[i].inputs.get(1))
                    .and_then(|bias| self.weights.get(bias))
                    .and_then(|bias| bias.dims.first().copied())
                    .filter(|&n| n > 0 && n % 2 == 0)
                    .ok_or("Missing EP317 gate bias")?;
                graph.slices(input, &[signal, gate], width / 2);
            }
            graph.tile_decoder();
        }
        Ok(self.encode(graph))
    }

    // Cut out the original Reshape/Transpose/Reshape. The tiled graphs
    // transpose on the device, while the small-batch path does it in Rust.
    fn block(&self, layer: usize) -> Result<std::ops::Range<usize>> {
        let input = if layer == 0 {
            "view".into()
        } else {
            format!("view_{}", layer * 8)
        };
        self.range(&input, &format!("add_{}", layer * 6 + 5))
    }

    pub(super) fn transformer(&self, axis: usize, batch: usize, layout: Layout) -> Result<Vec<u8>> {
        let (input, output, rows, width) = if axis == 0 {
            ("view", "add_5", BANDS, FRAMES)
        } else {
            ("view_8", "add_11", FRAMES, BANDS)
        };
        if layout.fused() {
            return self.fused(axis, batch, width, layout.device().is_some());
        }
        let shape = [batch as i64, width as i64, FEATURES as i64];
        let range = self.block(axis)?;
        let mut graph = Graph {
            name: output.into(),
            nodes: self.net.graph.nodes[range.clone()].to_vec(),
            inputs: vec![Value::float(input, &shape)],
            outputs: vec![Value::float(output, &shape)],
            weights: Vec::new(),
        };
        for w in self.weights(range) {
            if w.parameter() {
                graph.inputs.push(Value::float(&w.name, &w.dims));
            } else {
                // In this export the leading dimension in the fixed
                // Expand/Reshape constants is the independent batch axis.
                let mut constant = w.clone();
                if w.kind == 7 && w.raw.starts_with(&(rows as i64).to_le_bytes()) {
                    let mut raw = w.raw.to_vec();
                    raw[..8].copy_from_slice(&(batch as i64).to_le_bytes());
                    constant.raw = raw.into();
                }
                graph.weights.push(constant);
            }
        }
        if layout.device().is_some() {
            graph.tile_transformer(batch, width);
        }
        Ok(self.encode(graph))
    }

    pub(super) fn parameters(&self, layer: usize) -> Result<Vec<Tensor<f32>>> {
        // Match the transformer inputs in order of first use in the graph.
        self.weights(self.block(layer)?)
            .filter(|w| w.parameter())
            .map(|w| {
                let data: Vec<_> = w
                    .raw
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|&b| f32::from_le_bytes(b))
                    .collect();
                Ok(Tensor::from_array((w.dims.as_slice(), data))?)
            })
            .collect()
    }
}

impl Weight {
    fn parameter(&self) -> bool {
        // The only non-scalar floats shared across blocks are rotary positions.
        self.kind == 1
            && self.raw.len() > 4
            && self.name != "einsum"
            && !self.name.starts_with("cos_")
            && !self.name.starts_with("sin_")
    }
}
