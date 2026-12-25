//! Keep intermediate activations on the device. The encoder emits a grid of
//! tiles. Each transformer joins one row, computes attention across the full
//! sequence, then transposes and splits the result for the other axis.
//! Only the order of tile handles changes on the host.
use super::{Attribute, BANDS, FEATURES, FRAMES, Graph, Node, Value};
use prost::{Message, bytes::Bytes};

// Keep the largest attention matrix at 31 x 8 x 801 x 801 (~607 MiB).
// Two band groups and three frame groups give 5 calls per pair, 60 in all.
pub(in crate::playback::separation::roformer) const BAND_GROUPS: usize = 2;
pub(in crate::playback::separation::roformer) const FRAME_GROUPS: usize = 3;
const _: () = assert!(BANDS.is_multiple_of(BAND_GROUPS) && FRAMES.is_multiple_of(FRAME_GROUPS));
const BANDS_PER_TILE: usize = BANDS / BAND_GROUPS;
const FRAMES_PER_TILE: usize = FRAMES / FRAME_GROUPS;

fn concat(inputs: &[Value], output: &str, axis: usize) -> Bytes {
    Node {
        inputs: inputs.iter().map(|v| v.name.clone()).collect(),
        outputs: vec![output.into()],
        op: "Concat".into(),
        domain: String::new(),
        attributes: vec![Attribute::int("axis", axis)],
    }
    .encode_to_vec()
    .into()
}

fn transpose(input: &str, output: &str) -> Bytes {
    Node {
        inputs: vec![input.into()],
        outputs: vec![output.into()],
        op: "Transpose".into(),
        domain: String::new(),
        attributes: vec![Attribute {
            name: "perm".into(),
            integer: None,
            integers: vec![1, 0, 2],
            kind: 7,
        }],
    }
    .encode_to_vec()
    .into()
}

fn split(input: &str, outputs: &[Value], axis: usize) -> Bytes {
    Node {
        inputs: vec![input.into()],
        outputs: outputs.iter().map(|v| v.name.clone()).collect(),
        op: "Split".into(),
        domain: String::new(),
        attributes: vec![
            Attribute::int("axis", axis),
            Attribute::int("num_outputs", outputs.len()),
        ],
    }
    .encode_to_vec()
    .into()
}

fn tiles(name: &str, count: usize, height: usize, width: usize) -> Vec<Value> {
    (0..count)
        .map(|i| {
            Value::float(
                &format!("{name}_{i}"),
                &[height as i64, width as i64, FEATURES as i64],
            )
        })
        .collect()
}

fn grid() -> Vec<Value> {
    tiles(
        "tile",
        BAND_GROUPS * FRAME_GROUPS,
        BANDS_PER_TILE,
        FRAMES_PER_TILE,
    )
}

impl Graph {
    pub(super) fn tile_encoder(&mut self) {
        let bands = tiles("bands", BAND_GROUPS, BANDS_PER_TILE, FRAMES);
        self.nodes.push(split("view", &bands, 0));
        self.outputs = grid();
        for (row, group) in self.outputs.chunks(FRAME_GROUPS).zip(bands) {
            self.nodes.push(split(&group.name, row, 1));
        }
    }

    pub(super) fn tile_decoder(&mut self) {
        let bands = tiles("bands", BAND_GROUPS, BANDS_PER_TILE, FRAMES);
        self.inputs = grid();
        let mut nodes: Vec<_> = self
            .inputs
            .chunks(FRAME_GROUPS)
            .zip(&bands)
            .map(|(row, group)| concat(row, &group.name, 1))
            .collect();
        nodes.push(concat(&bands, "joined", 0));
        nodes.push(transpose("joined", "add_143"));
        self.nodes.splice(..0, nodes);
    }

    pub(super) fn tile_transformer(&mut self, batch: usize, width: usize) {
        let count = if width == FRAMES {
            FRAME_GROUPS
        } else {
            BAND_GROUPS
        };
        let inputs = tiles("in_tile", count, batch, width / count);
        self.nodes
            .insert(0, concat(&inputs, &self.inputs[0].name, 1));
        self.inputs.splice(..1, inputs);
        self.nodes
            .push(transpose(&self.outputs[0].name, "transposed"));
        self.outputs = tiles("out_tile", count, width / count, batch);
        self.nodes.push(split("transposed", &self.outputs, 0));
    }
}
