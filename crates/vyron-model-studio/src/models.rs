//! Model Studio: what a file of model weights holds, read without loading
//! it — its format, its tensors, their types and shapes, how many
//! parameters it has, its metadata — and whether opening it can run code.
//!
//! `safetensors` and GGUF hold numbers only. The formats of PyTorch
//! (`.pt`, `.pth`, `.bin`, `.ckpt`) and `.pkl` files are Python pickles:
//! loading one runs the functions it names. Their instructions are read
//! here, never run, and the functions they would call are sorted: the
//! usual ones of PyTorch and NumPy, the unknown ones, and the dangerous
//! ones (a shell command, a file written, code evaluated). A Keras model
//! describes its layers: one of them may hold Python code (`Lambda`).
//!
//! Then how much memory a model needs: to answer (its weights and the
//! cache of its context) and to be trained (fully, with LoRA, or QLoRA).

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// The format of a file of weights.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Hugging Face `safetensors`: a JSON header, then the numbers.
    Safetensors,
    /// GGUF, of llama.cpp and Ollama: quantized weights and metadata.
    Gguf,
    /// A ZIP of PyTorch (`torch.save`): a pickle and the tensors.
    TorchZip,
    /// A bare pickle (an old `torch.save`, `pickle.dump`, `joblib`).
    Pickle,
    /// ONNX: a graph and its weights (protobuf).
    Onnx,
    /// Keras / HDF5.
    Keras,
    /// A `.keras` file: a ZIP with a configuration and the weights.
    KerasZip,
}

impl Format {
    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            Format::Safetensors => "safetensors",
            Format::Gguf => "GGUF",
            Format::TorchZip => "PyTorch (zip)",
            Format::Pickle => "pickle",
            Format::Onnx => "ONNX",
            Format::Keras => "Keras / HDF5",
            Format::KerasZip => "Keras (.keras)",
        }
    }

    /// Whether loading it can run code by itself.
    pub fn runs_code(self) -> bool {
        matches!(self, Format::TorchZip | Format::Pickle)
    }
}

/// Whether a file is one of model weights, from its name.
pub fn is_model(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "safetensors"
            | "gguf"
            | "pt"
            | "pth"
            | "bin"
            | "ckpt"
            | "pkl"
            | "pickle"
            | "joblib"
            | "onnx"
            | "h5"
            | "keras"
    )
}

/// One tensor.
#[derive(Debug, Clone, PartialEq)]
pub struct Tensor {
    /// Its name (`model.layers.0.self_attn.q_proj.weight`).
    pub name: String,
    /// Its type (`BF16`, `Q4_K`…).
    pub dtype: String,
    /// Its shape.
    pub shape: Vec<u64>,
}

impl Tensor {
    /// How many numbers it holds.
    pub fn count(&self) -> u64 {
        self.shape.iter().product::<u64>().max(1)
    }
}

/// How safe loading the file is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Safety {
    /// Numbers only: nothing runs.
    Data,
    /// A pickle that calls only the usual functions of PyTorch and NumPy.
    Usual,
    /// A pickle that calls functions of its own (a class of the project,
    /// a library): they run when it is loaded; trust it if you know where
    /// it comes from.
    Unknown(Vec<String>),
    /// A pickle that would run a command, write a file or evaluate code.
    Dangerous(Vec<String>),
    /// A pickle that could not be read (compressed): treat it as unsafe.
    Unread,
    /// A Keras model whose layers hold Python code, or name some outside
    /// Keras.
    KerasCode(Vec<String>),
    /// A Keras model whose layers are not read: one may hold Python code.
    KerasUnread,
}

/// What a file of weights holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    /// Its format.
    pub format: Format,
    /// Its size on the disk.
    pub size: u64,
    /// Its tensors, as they come (empty when the format does not say).
    pub tensors: Vec<Tensor>,
    /// Its metadata, as text.
    pub metadata: BTreeMap<String, String>,
    /// Whether loading it can run code.
    pub safety: Safety,
    /// The functions its pickle calls (`module.name`), when it has one.
    pub globals: Vec<String>,
}

impl Model {
    /// How many parameters it has (0 when its tensors are not known).
    pub fn parameters(&self) -> u64 {
        self.tensors.iter().map(Tensor::count).sum()
    }

    /// Its parameters by type of number, the most first.
    pub fn by_dtype(&self) -> Vec<(String, u64)> {
        let mut m: BTreeMap<String, u64> = BTreeMap::new();
        for t in &self.tensors {
            *m.entry(t.dtype.clone()).or_default() += t.count();
        }
        let mut v: Vec<(String, u64)> = m.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v
    }

    /// Its tensors gathered by block (`model.layers.12`, `lm_head`…), in
    /// the order of the file: name, tensors, parameters.
    pub fn blocks(&self) -> Vec<(String, usize, u64)> {
        let mut out: Vec<(String, usize, u64)> = Vec::new();
        for t in &self.tensors {
            let key = block_of(&t.name);
            match out.iter_mut().find(|(k, ..)| *k == key) {
                Some(b) => {
                    b.1 += 1;
                    b.2 += t.count();
                }
                None => out.push((key, 1, t.count())),
            }
        }
        out
    }

    /// What can be read of its architecture, for the memory it needs.
    pub fn shape(&self) -> Shape {
        let mut s = Shape {
            parameters: self.parameters() as f64,
            ..Shape::default()
        };
        let arch = self.metadata.get("general.architecture").cloned();
        let meta = |key: &str| -> Option<f64> {
            let arch = arch.as_deref()?;
            self.metadata.get(&format!("{arch}.{key}"))?.parse().ok()
        };
        if let Some(v) = meta("block_count") {
            s.layers = v as u32;
        }
        if let Some(v) = meta("embedding_length") {
            s.hidden = v as u32;
        }
        if let Some(v) = meta("context_length") {
            s.context = v as u32;
        }
        if let (Some(h), Some(kv)) = (
            meta("attention.head_count"),
            meta("attention.head_count_kv"),
        ) && h > 0.0
        {
            s.kv_ratio = kv / h;
        }
        if s.layers == 0 {
            // The highest number after `layers.`, `h.`, `blocks.`, `blk.`.
            let mut most = None;
            for t in &self.tensors {
                let parts: Vec<&str> = t.name.split('.').collect();
                for w in parts.windows(2) {
                    if matches!(w[0], "layers" | "h" | "blocks" | "blk" | "layer")
                        && let Ok(n) = w[1].parse::<u32>()
                    {
                        most = Some(most.map_or(n, |m: u32| m.max(n)));
                    }
                }
            }
            if let Some(m) = most {
                s.layers = m + 1;
            }
        }
        if s.hidden == 0 {
            // The width of the embedding of the words.
            if let Some(t) = self
                .tensors
                .iter()
                .find(|t| t.name.contains("embed_tokens") || t.name.contains("token_embd"))
                && t.shape.len() == 2
            {
                s.hidden = t.shape[0].min(t.shape[1]) as u32;
            }
        }
        s
    }
}

/// The block a tensor belongs to: its name up to the number of its layer,
/// or its first part.
fn block_of(name: &str) -> String {
    let parts: Vec<&str> = name.split('.').collect();
    if let Some(i) = parts.iter().position(|p| p.parse::<u32>().is_ok()) {
        return parts[..=i].join(".");
    }
    match parts.len() {
        0 | 1 => name.to_owned(),
        2 => parts[0].to_owned(),
        _ => parts[..parts.len() - 2].join("."),
    }
}

/// Reads what a file of weights holds, without loading its numbers.
pub fn inspect(path: &Path) -> Result<Model, String> {
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let size = f.metadata().map_err(|e| e.to_string())?.len();
    let mut head = [0u8; 8];
    let n = read_up_to(&mut f, &mut head).map_err(|e| e.to_string())?;
    let head = &head[..n];
    f.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if head.starts_with(b"GGUF") {
        return gguf(&mut f, size);
    }
    if head.starts_with(b"PK\x03\x04") {
        let entries = zip_entries(&mut f, size)?;
        // A pickle is always looked at, whatever is beside it.
        if !entries.iter().any(|(n, ..)| n.ends_with(".pkl"))
            && (ext == "keras" || entries.iter().any(|(n, ..)| n == KERAS_CONFIG))
        {
            return Ok(keras_zip(&mut f, size, &entries));
        }
        return torch_zip(&mut f, size, &entries);
    }
    if head.first() == Some(&0x80) || ext == "pkl" || ext == "pickle" || ext == "joblib" {
        let mut bytes = Vec::new();
        f.take(64 << 20)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        let scan = scan_pickle(&bytes);
        return Ok(Model {
            format: Format::Pickle,
            size,
            tensors: Vec::new(),
            metadata: BTreeMap::new(),
            safety: scan.safety(),
            globals: scan.globals,
        });
    }
    if head == HDF5 || (ext == "h5" && hdf5_after_a_block(&mut f, size)) {
        return Ok(Model {
            format: Format::Keras,
            size,
            tensors: Vec::new(),
            metadata: BTreeMap::new(),
            safety: Safety::KerasUnread,
            globals: Vec::new(),
        });
    }
    if ext == "onnx" {
        return Ok(Model {
            format: Format::Onnx,
            size,
            tensors: Vec::new(),
            metadata: BTreeMap::new(),
            safety: Safety::Data,
            globals: Vec::new(),
        });
    }
    if n == 8 {
        let len = u64::from_le_bytes(head.try_into().unwrap_or([0; 8]));
        if len > 1 && len < 200 << 20 && len + 8 <= size {
            return safetensors(&mut f, size, len);
        }
    }
    Err("not a file of model weights".to_owned())
}

fn read_up_to(r: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

/// A `safetensors` file: its header, in JSON.
fn safetensors(f: &mut std::fs::File, size: u64, len: u64) -> Result<Model, String> {
    f.seek(SeekFrom::Start(8)).map_err(|e| e.to_string())?;
    let mut header = vec![0u8; len as usize];
    f.read_exact(&mut header).map_err(|e| e.to_string())?;
    let json: serde_json::Value =
        serde_json::from_slice(&header).map_err(|e| format!("safetensors: {e}"))?;
    let obj = json.as_object().ok_or("safetensors: not an object")?;
    let mut tensors = Vec::new();
    let mut metadata = BTreeMap::new();
    for (name, v) in obj {
        if name == "__metadata__" {
            if let Some(m) = v.as_object() {
                for (k, v) in m {
                    let text = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
                    metadata.insert(k.clone(), text);
                }
            }
            continue;
        }
        let dtype = v["dtype"].as_str().unwrap_or("?").to_owned();
        let shape = v["shape"]
            .as_array()
            .map(|a| a.iter().filter_map(|d| d.as_u64()).collect())
            .unwrap_or_default();
        let start = v["data_offsets"][0].as_u64().unwrap_or(0);
        tensors.push((
            start,
            Tensor {
                name: name.clone(),
                dtype,
                shape,
            },
        ));
    }
    tensors.sort_by_key(|(start, _)| *start);
    Ok(Model {
        format: Format::Safetensors,
        size,
        tensors: tensors.into_iter().map(|(_, t)| t).collect(),
        metadata,
        safety: Safety::Data,
        globals: Vec::new(),
    })
}

// ── GGUF ─────────────────────────────────────────────────────────────

struct Gguf<'a, R: Read> {
    r: &'a mut R,
    version: u32,
}

impl<R: Read> Gguf<'_, R> {
    fn bytes<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let mut b = [0u8; N];
        self.r
            .read_exact(&mut b)
            .map_err(|_| "GGUF: the file ends too soon".to_owned())?;
        Ok(b)
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.bytes()?))
    }
    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.bytes()?))
    }
    /// A count: 32 bits in version 1, 64 after.
    fn count(&mut self) -> Result<u64, String> {
        if self.version == 1 {
            Ok(self.u32()? as u64)
        } else {
            self.u64()
        }
    }
    fn string(&mut self) -> Result<String, String> {
        let len = self.count()?;
        if len > 1 << 30 {
            return Err("GGUF: a string too long".to_owned());
        }
        let mut b = vec![0u8; len as usize];
        self.r
            .read_exact(&mut b)
            .map_err(|_| "GGUF: the file ends too soon".to_owned())?;
        Ok(String::from_utf8_lossy(&b).into_owned())
    }
    /// A value of a type, as text (an array: its length and first items).
    fn value(&mut self, kind: u32) -> Result<String, String> {
        Ok(match kind {
            0 => self.bytes::<1>()?[0].to_string(),
            1 => (self.bytes::<1>()?[0] as i8).to_string(),
            2 => u16::from_le_bytes(self.bytes()?).to_string(),
            3 => i16::from_le_bytes(self.bytes()?).to_string(),
            4 => self.u32()?.to_string(),
            5 => i32::from_le_bytes(self.bytes()?).to_string(),
            6 => f32::from_le_bytes(self.bytes()?).to_string(),
            7 => (self.bytes::<1>()?[0] != 0).to_string(),
            8 => self.string()?,
            9 => {
                let item = self.u32()?;
                let len = self.count()?;
                let mut first = Vec::new();
                for i in 0..len {
                    let v = self.value(item)?;
                    if i < 4 {
                        first.push(v);
                    }
                }
                let more = if len > 4 { ", …" } else { "" };
                format!("[{len}] {}{more}", first.join(", "))
            }
            10 => self.u64()?.to_string(),
            11 => i64::from_le_bytes(self.bytes()?).to_string(),
            12 => f64::from_le_bytes(self.bytes()?).to_string(),
            k => return Err(format!("GGUF: unknown type of value {k}")),
        })
    }
}

/// The name of a type of tensor of GGML.
pub fn ggml_type(t: u32) -> &'static str {
    match t {
        0 => "F32",
        1 => "F16",
        2 => "Q4_0",
        3 => "Q4_1",
        6 => "Q5_0",
        7 => "Q5_1",
        8 => "Q8_0",
        9 => "Q8_1",
        10 => "Q2_K",
        11 => "Q3_K",
        12 => "Q4_K",
        13 => "Q5_K",
        14 => "Q6_K",
        15 => "Q8_K",
        16 => "IQ2_XXS",
        17 => "IQ2_XS",
        18 => "IQ3_XXS",
        19 => "IQ1_S",
        20 => "IQ4_NL",
        21 => "IQ3_S",
        22 => "IQ2_S",
        23 => "IQ4_XS",
        24 => "I8",
        25 => "I16",
        26 => "I32",
        27 => "I64",
        28 => "F64",
        29 => "IQ1_M",
        30 => "BF16",
        34 => "TQ1_0",
        35 => "TQ2_0",
        39 => "MXFP4",
        _ => "?",
    }
}

fn gguf(f: &mut std::fs::File, size: u64) -> Result<Model, String> {
    let mut r = std::io::BufReader::with_capacity(1 << 16, f);
    let mut g = Gguf {
        r: &mut r,
        version: 0,
    };
    let _magic: [u8; 4] = g.bytes()?;
    g.version = g.u32()?;
    if !(1..=3).contains(&g.version) {
        return Err(format!("GGUF: version {} not known", g.version));
    }
    let tensors_count = g.count()?;
    let kv_count = g.count()?;
    let mut metadata = BTreeMap::new();
    for _ in 0..kv_count {
        let key = g.string()?;
        let kind = g.u32()?;
        let value = g.value(kind)?;
        metadata.insert(key, value);
    }
    let mut tensors = Vec::new();
    for _ in 0..tensors_count.min(1 << 20) {
        let name = g.string()?;
        let dims = g.u32()?;
        let mut shape = Vec::new();
        for _ in 0..dims.min(8) {
            shape.push(g.count()?);
        }
        let kind = g.u32()?;
        let _offset = g.u64()?;
        tensors.push(Tensor {
            name,
            dtype: ggml_type(kind).to_owned(),
            shape,
        });
    }
    Ok(Model {
        format: Format::Gguf,
        size,
        tensors,
        metadata,
        safety: Safety::Data,
        globals: Vec::new(),
    })
}

// ── ZIP of PyTorch and of Keras ──────────────────────────────────────

/// An entry of a ZIP: name, method, offset of the local header, compressed
/// size.
type ZipEntry = (String, u16, u64, u64);

/// The entries of a ZIP.
fn zip_entries(f: &mut std::fs::File, size: u64) -> Result<Vec<ZipEntry>, String> {
    let io = |e: std::io::Error| e.to_string();
    let tail = size.min(65_557);
    f.seek(SeekFrom::Start(size - tail)).map_err(io)?;
    let mut end = vec![0u8; tail as usize];
    f.read_exact(&mut end).map_err(io)?;
    let at = (0..end.len().saturating_sub(21))
        .rev()
        .find(|&i| end[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
        .ok_or("zip: no directory")?;
    let le16 = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let le32 = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let le64 = |b: &[u8], i: usize| {
        u64::from_le_bytes([
            b[i],
            b[i + 1],
            b[i + 2],
            b[i + 3],
            b[i + 4],
            b[i + 5],
            b[i + 6],
            b[i + 7],
        ])
    };
    let mut count = le16(&end, at + 10) as u64;
    let mut dir = le32(&end, at + 16) as u64;
    // ZIP64: the locator just before.
    if (count == 0xFFFF || dir == 0xFFFF_FFFF)
        && at >= 20
        && end[at - 20..at - 16] == [0x50, 0x4b, 0x06, 0x07]
    {
        let z64 = le64(&end, at - 12);
        f.seek(SeekFrom::Start(z64)).map_err(io)?;
        let mut rec = [0u8; 56];
        f.read_exact(&mut rec).map_err(io)?;
        if rec[..4] == [0x50, 0x4b, 0x06, 0x06] {
            count = le64(&rec, 32);
            dir = le64(&rec, 48);
        }
    }
    f.seek(SeekFrom::Start(dir)).map_err(io)?;
    let mut r = std::io::BufReader::new(&mut *f);
    let mut out = Vec::new();
    for _ in 0..count.min(1 << 20) {
        let mut h = [0u8; 46];
        if r.read_exact(&mut h).is_err() || h[..4] != [0x50, 0x4b, 0x01, 0x02] {
            break;
        }
        let method = le16(&h, 10);
        let mut csize = le32(&h, 20) as u64;
        let usize_ = le32(&h, 24) as u64;
        let (nl, el, cl) = (
            le16(&h, 28) as usize,
            le16(&h, 30) as usize,
            le16(&h, 32) as usize,
        );
        let mut offset = le32(&h, 42) as u64;
        let mut rest = vec![0u8; nl + el + cl];
        r.read_exact(&mut rest).map_err(io)?;
        let name = String::from_utf8_lossy(&rest[..nl]).into_owned();
        // ZIP64 sizes and offset, in that order, for those set to all ones.
        let extra = &rest[nl..nl + el];
        let mut i = 0;
        while i + 4 <= extra.len() {
            let (id, len) = (le16(extra, i), le16(extra, i + 2) as usize);
            if id == 1 {
                let mut j = i + 4;
                let mut next = || {
                    let v = (j + 8 <= extra.len()).then(|| le64(extra, j));
                    j += 8;
                    v
                };
                if usize_ == 0xFFFF_FFFF {
                    next();
                }
                if csize == 0xFFFF_FFFF {
                    csize = next().unwrap_or(csize);
                }
                if offset == 0xFFFF_FFFF {
                    offset = next().unwrap_or(offset);
                }
            }
            i += 4 + len;
        }
        out.push((name, method, offset, csize));
    }
    Ok(out)
}

/// The bytes of an entry that is not compressed.
fn zip_bytes(f: &mut std::fs::File, offset: u64, csize: u64) -> std::io::Result<Vec<u8>> {
    f.seek(SeekFrom::Start(offset))?;
    let mut local = [0u8; 30];
    f.read_exact(&mut local)?;
    let skip = u16::from_le_bytes([local[26], local[27]]) as i64
        + u16::from_le_bytes([local[28], local[29]]) as i64;
    f.seek(SeekFrom::Current(skip))?;
    let mut bytes = vec![0u8; csize as usize];
    f.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn torch_zip(f: &mut std::fs::File, size: u64, entries: &[ZipEntry]) -> Result<Model, String> {
    let mut metadata = BTreeMap::new();
    let storages = entries
        .iter()
        .filter(|(n, ..)| n.contains("/data/") && !n.ends_with('/'))
        .count();
    metadata.insert("storages".to_owned(), storages.to_string());
    let mut globals = Vec::new();
    let mut safety = Safety::Usual;
    let pickles: Vec<&ZipEntry> = entries
        .iter()
        .filter(|(n, ..)| n.ends_with(".pkl"))
        .collect();
    if pickles.is_empty() {
        safety = Safety::Unread;
    }
    for (_, method, offset, csize) in pickles {
        if *method != 0 || *csize > 512 << 20 {
            safety = Safety::Unread;
            continue;
        }
        let bytes = zip_bytes(f, *offset, *csize).map_err(|e| e.to_string())?;
        let scan = scan_pickle(&bytes);
        safety = worst(safety, scan.safety());
        for g in scan.globals {
            if !globals.contains(&g) {
                globals.push(g);
            }
        }
    }
    Ok(Model {
        format: Format::TorchZip,
        size,
        tensors: Vec::new(),
        metadata,
        safety,
        globals,
    })
}

/// The entry of a `.keras` file that describes the model, in JSON.
const KERAS_CONFIG: &str = "config.json";

/// What an HDF5 file starts with.
const HDF5: &[u8] = b"\x89HDF\r\n\x1a\n";

/// Whether a file is HDF5 with a block of its own before: the signature is
/// then at 512 bytes, or twice that, and so on.
fn hdf5_after_a_block(f: &mut std::fs::File, size: u64) -> bool {
    let mut at = 512;
    while at < size {
        let mut head = [0u8; 8];
        if f.seek(SeekFrom::Start(at)).is_ok() && f.read_exact(&mut head).is_ok() && head == HDF5 {
            return true;
        }
        at *= 2;
    }
    false
}

/// A `.keras` file: `config.json`, `metadata.json`, `model.weights.h5`.
fn keras_zip(f: &mut std::fs::File, size: u64, entries: &[ZipEntry]) -> Model {
    let mut code = Vec::new();
    let mut read = false;
    for (_, method, offset, csize) in entries.iter().filter(|(n, ..)| n == KERAS_CONFIG) {
        // Keras does not compress it.
        let bytes = if *method == 0 && *csize <= 64 << 20 {
            zip_bytes(f, *offset, *csize).unwrap_or_default()
        } else {
            Vec::new()
        };
        let config = serde_json::from_slice::<serde_json::Value>(&bytes);
        read = config.is_ok();
        if let Ok(config) = config {
            keras_code(&config, &mut code);
        } else {
            break;
        }
    }
    let dangerous: Vec<String> = code
        .iter()
        .filter(|g| verdict(g) == Verdict::Dangerous)
        .cloned()
        .collect();
    Model {
        format: Format::KerasZip,
        size,
        tensors: Vec::new(),
        metadata: BTreeMap::new(),
        safety: if !dangerous.is_empty() {
            Safety::Dangerous(dangerous)
        } else if !code.is_empty() {
            Safety::KerasCode(code.clone())
        } else if read {
            Safety::Data
        } else {
            Safety::KerasUnread
        },
        globals: code,
    }
}

/// The Python code a Keras configuration holds or calls: its `Lambda`
/// layers, and what it names outside the layers of Keras.
fn keras_code(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::Array(a) => a.iter().for_each(|v| keras_code(v, out)),
        serde_json::Value::Object(o) => {
            let text = |key: &str| o.get(key).and_then(|v| v.as_str());
            if let Some(class) = text("class_name") {
                // A function is named by its configuration.
                let function = text("config").filter(|_| class == "function");
                let name = function.unwrap_or(class);
                let module = text("module").unwrap_or("");
                let mut parts = module.split('.');
                let called = match parts.next().unwrap_or("") {
                    // A function kept as code, whatever module is given.
                    _ if class == "__lambda__" => Some("Lambda".to_owned()),
                    "" | "keras" | "tf_keras" if class == "Lambda" => Some("Lambda".to_owned()),
                    // Those of Keras that read or write files.
                    "keras" | "tf_keras" => (function.is_some()
                        && parts.any(|p| matches!(p, "utils" | "saving" | "models" | "config")))
                    .then(|| format!("{module}.{name}")),
                    // No module: a class the program loading it registered.
                    "" => None,
                    top => {
                        let global = format!("{module}.{name}");
                        // Older versions say `builtins` for any function.
                        let listed = match verdict(&global) {
                            Verdict::Dangerous => true,
                            Verdict::Unknown => top != "builtins",
                            Verdict::Usual => false,
                        };
                        listed.then_some(global)
                    }
                };
                if let Some(called) = called
                    && !out.contains(&called)
                {
                    out.push(called);
                }
            }
            o.values().for_each(|v| keras_code(v, out));
        }
        _ => {}
    }
}

fn rank(s: &Safety) -> u8 {
    match s {
        Safety::Data => 0,
        Safety::Usual => 1,
        Safety::Unknown(_) | Safety::KerasCode(_) => 2,
        Safety::Unread | Safety::KerasUnread => 3,
        Safety::Dangerous(_) => 4,
    }
}

fn worst(a: Safety, b: Safety) -> Safety {
    match (a, b) {
        (Safety::Dangerous(mut x), Safety::Dangerous(y)) => {
            x.extend(y);
            Safety::Dangerous(x)
        }
        (Safety::Unknown(mut x), Safety::Unknown(y)) => {
            x.extend(y);
            Safety::Unknown(x)
        }
        (a, b) => {
            if rank(&a) >= rank(&b) {
                a
            } else {
                b
            }
        }
    }
}

// ── Pickle ───────────────────────────────────────────────────────────

/// What a pickle would call.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PickleScan {
    /// The functions and classes it names, `module.name`, once each.
    pub globals: Vec<String>,
    /// Whether its instructions were read to the end.
    pub complete: bool,
}

impl PickleScan {
    /// How safe it is to load.
    pub fn safety(&self) -> Safety {
        let dangerous: Vec<String> = self
            .globals
            .iter()
            .filter(|g| verdict(g) == Verdict::Dangerous)
            .cloned()
            .collect();
        if !dangerous.is_empty() {
            return Safety::Dangerous(dangerous);
        }
        let unknown: Vec<String> = self
            .globals
            .iter()
            .filter(|g| verdict(g) == Verdict::Unknown)
            .cloned()
            .collect();
        if !unknown.is_empty() {
            return Safety::Unknown(unknown);
        }
        if !self.complete {
            return Safety::Unread;
        }
        Safety::Usual
    }
}

/// What a function named by a pickle is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Of PyTorch, NumPy, the containers of Python.
    Usual,
    /// Of a library or of the project.
    Unknown,
    /// It runs commands, writes files, evaluates code, opens connections.
    Dangerous,
}

/// Sorts a function named by a pickle (`module.name`).
pub fn verdict(global: &str) -> Verdict {
    let (module, name) = global.rsplit_once('.').unwrap_or(("", global));
    let top = module.split('.').next().unwrap_or("");
    const DANGEROUS_MODULES: &[&str] = &[
        "os",
        "posix",
        "nt",
        "subprocess",
        "sys",
        "socket",
        "shutil",
        "runpy",
        "webbrowser",
        "pty",
        "importlib",
        "ctypes",
        "pickle",
        "_pickle",
        "marshal",
        "code",
        "codeop",
        "commands",
        "multiprocessing",
        "asyncio",
        "http",
        "httplib",
        "urllib",
        "urllib2",
        "requests",
        "ftplib",
        "smtplib",
        "telnetlib",
        "tempfile",
        "pathlib",
        "glob",
        "signal",
        "platform",
        "pip",
        "setuptools",
        "torch.hub",
        "dill",
    ];
    const DANGEROUS_BUILTINS: &[&str] = &[
        "eval",
        "exec",
        "compile",
        "open",
        "__import__",
        "getattr",
        "setattr",
        "delattr",
        "apply",
        "breakpoint",
        "input",
        "globals",
        "locals",
        "vars",
        "execfile",
        "file",
        "reload",
    ];
    if DANGEROUS_MODULES.contains(&top) || DANGEROUS_MODULES.contains(&module) {
        return Verdict::Dangerous;
    }
    if matches!(module, "builtins" | "__builtin__" | "__builtins__")
        && DANGEROUS_BUILTINS.contains(&name)
    {
        return Verdict::Dangerous;
    }
    if module == "operator" && matches!(name, "attrgetter" | "methodcaller") {
        return Verdict::Dangerous;
    }
    if matches!(
        top,
        "torch" | "numpy" | "collections" | "_codecs" | "__torch__"
    ) {
        return Verdict::Usual;
    }
    if matches!(module, "builtins" | "__builtin__" | "copy_reg" | "copyreg")
        && matches!(
            name,
            "set"
                | "frozenset"
                | "slice"
                | "bytearray"
                | "complex"
                | "dict"
                | "list"
                | "tuple"
                | "int"
                | "float"
                | "bool"
                | "str"
                | "bytes"
                | "object"
                | "range"
                | "_reconstructor"
        )
    {
        return Verdict::Usual;
    }
    Verdict::Unknown
}

/// Reads the instructions of a pickle (never runs them): the functions
/// and classes it names.
pub fn scan_pickle(b: &[u8]) -> PickleScan {
    let mut scan = PickleScan::default();
    let mut i = 0;
    // The strings pushed last, to name what `STACK_GLOBAL` takes.
    let mut strings: Vec<Option<String>> = Vec::new();
    let mut memo: BTreeMap<u64, Option<String>> = BTreeMap::new();
    let add = |scan: &mut PickleScan, g: String| {
        if !scan.globals.contains(&g) {
            scan.globals.push(g);
        }
    };
    let le = |s: &[u8]| s.iter().rev().fold(0u64, |a, &x| (a << 8) | x as u64);
    while i < b.len() {
        let op = b[i];
        i += 1;
        let line = |i: usize| b[i..].iter().position(|&c| c == b'\n');
        macro_rules! take {
            ($n:expr) => {{
                let n: usize = $n;
                if i + n > b.len() {
                    return scan;
                }
                let s = &b[i..i + n];
                i += n;
                s
            }};
        }
        match op {
            b'.' => {
                // STOP: a protocol 0 pickle may be followed by another.
                scan.complete = true;
                strings.clear();
                continue;
            }
            // GLOBAL, INST: two lines.
            b'c' | b'i' => {
                let Some(a) = line(i) else { return scan };
                let module = String::from_utf8_lossy(&b[i..i + a]).into_owned();
                i += a + 1;
                let Some(c) = line(i) else { return scan };
                let name = String::from_utf8_lossy(&b[i..i + c]).into_owned();
                i += c + 1;
                add(&mut scan, format!("{module}.{name}"));
                strings.push(None);
            }
            0x93 => {
                // STACK_GLOBAL: module and name, pushed before.
                let n = strings.len();
                if n >= 2
                    && let (Some(m), Some(name)) = (&strings[n - 2], &strings[n - 1])
                {
                    add(&mut scan, format!("{m}.{name}"));
                } else {
                    add(&mut scan, "?.?".to_owned());
                }
                strings.truncate(n.saturating_sub(2));
                strings.push(None);
            }
            // A line of text: INT, LONG, FLOAT, STRING, UNICODE, PERSID, GET, PUT.
            b'I' | b'L' | b'F' | b'S' | b'V' | b'P' | b'g' | b'p' => {
                let Some(a) = line(i) else { return scan };
                let text = String::from_utf8_lossy(&b[i..i + a]).into_owned();
                i += a + 1;
                match op {
                    b'S' | b'V' => strings.push(Some(text.trim_matches(['\'', '"']).to_owned())),
                    b'g' => {
                        let v = text
                            .parse()
                            .ok()
                            .and_then(|k| memo.get(&k).cloned())
                            .flatten();
                        strings.push(v);
                    }
                    b'p' => {
                        if let Ok(k) = text.parse() {
                            memo.insert(k, strings.last().cloned().flatten());
                        }
                    }
                    _ => strings.push(None),
                }
            }
            // A string with its length.
            b'X' | b'T' | b'B' => {
                let n = le(take!(4)) as usize;
                let s = take!(n);
                strings.push((op == b'X').then(|| String::from_utf8_lossy(s).into_owned()));
            }
            0x8c | b'U' | b'C' => {
                let n = take!(1)[0] as usize;
                let s = take!(n);
                strings.push((op == 0x8c).then(|| String::from_utf8_lossy(s).into_owned()));
            }
            0x8d | 0x8e | 0x96 => {
                let n = le(take!(8));
                if n > b.len() as u64 {
                    return scan;
                }
                let s = take!(n as usize);
                strings.push((op == 0x8d).then(|| String::from_utf8_lossy(s).into_owned()));
            }
            0x8a => {
                let n = take!(1)[0] as usize;
                take!(n);
                strings.push(None);
            }
            0x8b => {
                let n = le(take!(4)) as usize;
                take!(n);
                strings.push(None);
            }
            // Memo.
            b'q' => {
                let k = take!(1)[0] as u64;
                memo.insert(k, strings.last().cloned().flatten());
            }
            b'r' => {
                let k = le(take!(4));
                memo.insert(k, strings.last().cloned().flatten());
            }
            0x94 => {
                let k = memo.len() as u64;
                memo.insert(k, strings.last().cloned().flatten());
            }
            b'h' => {
                let k = take!(1)[0] as u64;
                strings.push(memo.get(&k).cloned().flatten());
            }
            b'j' => {
                let k = le(take!(4));
                strings.push(memo.get(&k).cloned().flatten());
            }
            // Fixed arguments.
            b'K' | 0x80 | 0x82 => {
                take!(1);
                if op != 0x80 {
                    strings.push(None);
                }
            }
            b'M' | 0x83 => {
                take!(2);
                strings.push(None);
            }
            b'J' | 0x84 => {
                take!(4);
                strings.push(None);
            }
            b'G' => {
                take!(8);
                strings.push(None);
            }
            0x95 => {
                take!(8);
            }
            // No argument.
            b'(' | b'0' | b'1' | b'2' | b'N' | b'Q' | b'R' | b'a' | b'b' | b'd' | b'}' | b'e'
            | b'l' | b']' | b'o' | b's' | b't' | b')' | b'u' | 0x81 | 0x85 | 0x86 | 0x87 | 0x88
            | 0x89 | 0x8f | 0x90 | 0x91 | 0x92 | 0x97 | 0x98 => {
                if matches!(op, b'N' | 0x88 | 0x89 | b'}' | b']' | b')' | 0x8f) {
                    strings.push(None);
                }
            }
            _ => return scan,
        }
        if strings.len() > 64 {
            strings.drain(..32);
        }
    }
    scan
}

// ── Templates ────────────────────────────────────────────────────────

/// A project to start a model from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kit {
    /// A model of one's own on top of a base model, with Ollama.
    Ollama,
    /// A language model fine-tuned with LoRA (Hugging Face, TRL, PEFT).
    Lora,
    /// A neural network trained with PyTorch from scratch.
    Pytorch,
    /// A classifier with scikit-learn.
    Sklearn,
}

impl Kit {
    /// Every kit.
    pub const ALL: [Kit; 4] = [Kit::Ollama, Kit::Lora, Kit::Pytorch, Kit::Sklearn];

    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            Kit::Ollama => "Ollama Modelfile",
            Kit::Lora => "LoRA / QLoRA (Hugging Face)",
            Kit::Pytorch => "PyTorch",
            Kit::Sklearn => "scikit-learn",
        }
    }

    /// Its files: path, then text, where `{name}` is the name of the model.
    pub fn files(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Kit::Ollama => &[
                (
                    "Modelfile",
                    include_str!("model_templates/ollama/Modelfile"),
                ),
                (
                    "README.md",
                    include_str!("model_templates/ollama/README.md"),
                ),
            ],
            Kit::Lora => &[
                (
                    "train_lora.py",
                    include_str!("model_templates/lora/train_lora.py"),
                ),
                (
                    "requirements.txt",
                    include_str!("model_templates/lora/requirements.txt"),
                ),
                (
                    "data/train.jsonl",
                    include_str!("model_templates/lora/data/train.jsonl"),
                ),
                (
                    "data/valid.jsonl",
                    include_str!("model_templates/lora/data/valid.jsonl"),
                ),
                ("README.md", include_str!("model_templates/lora/README.md")),
            ],
            Kit::Pytorch => &[
                ("train.py", include_str!("model_templates/pytorch/train.py")),
                (
                    "requirements.txt",
                    include_str!("model_templates/pytorch/requirements.txt"),
                ),
                (
                    "README.md",
                    include_str!("model_templates/pytorch/README.md"),
                ),
            ],
            Kit::Sklearn => &[
                ("train.py", include_str!("model_templates/sklearn/train.py")),
                ("data.csv", include_str!("model_templates/sklearn/data.csv")),
                (
                    "requirements.txt",
                    include_str!("model_templates/sklearn/requirements.txt"),
                ),
                (
                    "README.md",
                    include_str!("model_templates/sklearn/README.md"),
                ),
            ],
        }
    }

    /// The file to open first.
    pub fn main(self) -> &'static str {
        match self {
            Kit::Ollama => "Modelfile",
            Kit::Lora => "train_lora.py",
            Kit::Pytorch | Kit::Sklearn => "train.py",
        }
    }
}

/// A name fit for a model and a folder of every system: letters, digits, `-`
/// and `_`.
pub fn model_name(text: &str) -> String {
    let s: String = text
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    vyron_core::paths::usable(s.trim_matches('-').to_owned(), "model")
}

/// Writes a kit into a new or empty folder; the files written.
pub fn create(kit: Kit, dir: &Path, name: &str) -> std::io::Result<Vec<std::path::PathBuf>> {
    if dir.exists() && std::fs::read_dir(dir)?.next().is_some() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("{} is not empty", vyron_core::paths::readable(dir)),
        ));
    }
    let mut written = Vec::new();
    for (path, text) in kit.files() {
        let full = dir.join(path);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&full, text.replace("{name}", name))?;
        written.push(full);
    }
    Ok(written)
}

// ── Memory ───────────────────────────────────────────────────────────

/// What sets the memory a model needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    /// Its parameters.
    pub parameters: f64,
    /// Its layers (0: not known).
    pub layers: u32,
    /// The width of its layers (0: not known).
    pub hidden: u32,
    /// Heads of keys and values over heads of queries (grouped attention).
    pub kv_ratio: f64,
    /// The longest context it takes (0: not known).
    pub context: u32,
}

impl Default for Shape {
    fn default() -> Shape {
        Shape {
            parameters: 0.0,
            layers: 0,
            hidden: 0,
            kv_ratio: 1.0,
            context: 0,
        }
    }
}

/// How the weights are stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Precision {
    /// 32-bit floats.
    F32,
    /// 16-bit floats (FP16, BF16).
    F16,
    /// 8 bits (Q8_0, int8).
    Q8,
    /// About 6.5 bits (Q6_K).
    Q6,
    /// About 5.5 bits (Q5_K_M).
    Q5,
    /// About 4.5 bits (Q4_K_M, the usual choice of Ollama).
    Q4,
    /// About 3.4 bits (Q3_K_M).
    Q3,
    /// About 2.6 bits (Q2_K).
    Q2,
}

impl Precision {
    /// Every precision, from the largest.
    pub const ALL: [Precision; 8] = [
        Precision::F32,
        Precision::F16,
        Precision::Q8,
        Precision::Q6,
        Precision::Q5,
        Precision::Q4,
        Precision::Q3,
        Precision::Q2,
    ];

    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            Precision::F32 => "FP32",
            Precision::F16 => "FP16 / BF16",
            Precision::Q8 => "Q8_0 / int8",
            Precision::Q6 => "Q6_K",
            Precision::Q5 => "Q5_K_M",
            Precision::Q4 => "Q4_K_M",
            Precision::Q3 => "Q3_K_M",
            Precision::Q2 => "Q2_K",
        }
    }

    /// Bytes for each parameter.
    pub fn bytes(self) -> f64 {
        match self {
            Precision::F32 => 4.0,
            Precision::F16 => 2.0,
            Precision::Q8 => 1.0625,
            Precision::Q6 => 0.8203,
            Precision::Q5 => 0.6875,
            Precision::Q4 => 0.5625,
            Precision::Q3 => 0.4297,
            Precision::Q2 => 0.3281,
        }
    }

    /// The precision of a type of tensor, if it is one of these.
    pub fn of_dtype(dtype: &str) -> Option<Precision> {
        let d = dtype.to_ascii_uppercase();
        Some(match d.as_str() {
            "F32" | "FLOAT32" => Precision::F32,
            "F16" | "BF16" | "FLOAT16" | "BFLOAT16" => Precision::F16,
            _ if d.starts_with("Q8") || d == "I8" || d == "INT8" || d.starts_with("F8") => {
                Precision::Q8
            }
            _ if d.starts_with("Q6") => Precision::Q6,
            _ if d.starts_with("Q5") => Precision::Q5,
            _ if d.starts_with("Q4") || d.starts_with("IQ4") || d == "MXFP4" => Precision::Q4,
            _ if d.starts_with("Q3") || d.starts_with("IQ3") => Precision::Q3,
            _ if d.starts_with("Q2") || d.starts_with("IQ2") || d.starts_with("IQ1") => {
                Precision::Q2
            }
            _ => return None,
        })
    }
}

/// How a model is trained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Training {
    /// Every weight, with Adam in mixed precision.
    Full,
    /// LoRA: the weights frozen in 16 bits, small adapters trained.
    Lora,
    /// QLoRA: the weights frozen in 4 bits, small adapters trained.
    Qlora,
}

/// Memory, in bytes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Need {
    /// The weights.
    pub weights: f64,
    /// The cache of the context (to answer) or the activations and the
    /// state of the optimizer (to train).
    pub extra: f64,
    /// All of it, with what the runtime adds.
    pub total: f64,
}

/// The memory needed to answer with a context of `context` tokens.
pub fn inference(shape: &Shape, precision: Precision, context: u32) -> Need {
    let weights = shape.parameters * precision.bytes();
    // Keys and values, 16 bits, for each layer and token.
    let hidden = if shape.hidden > 0 {
        shape.hidden as f64
    } else {
        // Without the width, from the size: about √(params / 12 / layers).
        let layers = shape.layers.max(32) as f64;
        (shape.parameters / 12.0 / layers).sqrt()
    };
    let layers = if shape.layers > 0 {
        shape.layers as f64
    } else {
        (shape.parameters / (12.0 * hidden * hidden)).max(1.0)
    };
    let kv = 2.0 * layers * context as f64 * hidden * shape.kv_ratio * 2.0;
    // And what the runtime itself holds (a GPU context, buffers).
    let total = (weights + kv) * 1.08 + 300.0 * 1024.0 * 1024.0;
    Need {
        weights,
        extra: kv,
        total,
    }
}

/// The memory needed to train, with batches of `tokens` tokens.
pub fn training(shape: &Shape, how: Training, tokens: u32) -> Need {
    let p = shape.parameters;
    let (weights, state) = match how {
        // Weights in 16 bits, a copy in 32, gradients, Adam's two moments.
        Training::Full => (2.0 * p, 14.0 * p),
        // Adapters of about 0.5 % of the weights, trained fully: rank 16
        // on every linear layer of a model of 8 billion parameters.
        Training::Lora => (2.0 * p, 0.005 * p * 16.0),
        Training::Qlora => (Precision::Q4.bytes() * p, 0.005 * p * 16.0),
    };
    let hidden = if shape.hidden > 0 {
        shape.hidden as f64
    } else {
        (p / 12.0 / 32.0).sqrt()
    };
    let layers = if shape.layers > 0 {
        shape.layers as f64
    } else {
        32.0
    };
    // Activations kept with checkpointing: a few vectors a layer and token.
    let activations = tokens as f64 * hidden * layers * 2.0 * 4.0;
    let extra = state + activations;
    Need {
        weights,
        extra,
        total: (weights + extra) * 1.1,
    }
}

/// The memory of this computer, in bytes (0 if it cannot be read).
pub fn memory_here() -> u64 {
    static MEMORY: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *MEMORY.get_or_init(|| {
        let Ok(mut sys) = sysinfo::System::new() else {
            return 0;
        };
        sys.refresh_memory();
        sys.total_memory()
    })
}

/// A size in words: `1.2 GB`, `350 MB`.
pub fn human(bytes: f64) -> String {
    let gb = bytes / 1e9;
    if gb >= 100.0 {
        format!("{gb:.0} GB")
    } else if gb >= 1.0 {
        format!("{gb:.1} GB")
    } else if bytes >= 1e6 {
        format!("{:.0} MB", bytes / 1e6)
    } else if bytes >= 1e3 {
        format!("{:.0} KB", bytes / 1e3)
    } else {
        format!("{bytes:.0} B")
    }
}

/// A count of parameters in words: `7.24 B`, `125 M`.
pub fn count(n: f64) -> String {
    if n >= 1e9 {
        format!("{:.2} B", n / 1e9)
    } else if n >= 1e6 {
        format!("{:.0} M", n / 1e6)
    } else if n >= 1e3 {
        format!("{:.0} K", n / 1e3)
    } else {
        format!("{n:.0}")
    }
}

/// Reads a count of parameters as written: `7b`, `1.5B`, `350m`, `8e9`.
pub fn parse_count(text: &str) -> Option<f64> {
    let t = text
        .trim()
        .to_ascii_lowercase()
        .replace([' ', '_', ','], "");
    let (num, mul) = match t.chars().last()? {
        'b' => (&t[..t.len() - 1], 1e9),
        'm' => (&t[..t.len() - 1], 1e6),
        'k' => (&t[..t.len() - 1], 1e3),
        't' => (&t[..t.len() - 1], 1e12),
        _ => (t.as_str(), 1.0),
    };
    let v: f64 = num.parse().ok()?;
    (v > 0.0).then_some(v * mul)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("vyron-models-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    #[test]
    fn reads_a_safetensors_header() {
        let header = r#"{"__metadata__":{"format":"pt"},"model.layers.1.mlp.weight":{"dtype":"BF16","shape":[4,8],"data_offsets":[64,128]},"model.embed_tokens.weight":{"dtype":"BF16","shape":[100,8],"data_offsets":[0,64]},"model.layers.0.mlp.weight":{"dtype":"F32","shape":[4,8],"data_offsets":[128,256]}}"#;
        let mut b = (header.len() as u64).to_le_bytes().to_vec();
        b.extend(header.as_bytes());
        b.extend(vec![0u8; 256]);
        let m = inspect(&temp("a.safetensors", &b)).unwrap();
        assert_eq!(m.format, Format::Safetensors);
        assert_eq!(m.safety, Safety::Data);
        assert_eq!(m.parameters(), 800 + 32 + 32);
        assert_eq!(
            m.tensors[0].name, "model.embed_tokens.weight",
            "in the order of the file"
        );
        assert_eq!(m.metadata["format"], "pt");
        assert_eq!(m.by_dtype()[0], ("BF16".to_owned(), 832));
        let blocks = m.blocks();
        assert_eq!(blocks[1], ("model.layers.1".to_owned(), 1, 32));
        let s = m.shape();
        assert_eq!((s.layers, s.hidden), (2, 8));
    }

    fn gguf_string(b: &mut Vec<u8>, s: &str) {
        b.extend((s.len() as u64).to_le_bytes());
        b.extend(s.as_bytes());
    }

    #[test]
    fn reads_a_gguf_file() {
        let mut b = b"GGUF".to_vec();
        b.extend(3u32.to_le_bytes());
        b.extend(2u64.to_le_bytes()); // tensors
        b.extend(4u64.to_le_bytes()); // keys
        gguf_string(&mut b, "general.architecture");
        b.extend(8u32.to_le_bytes());
        gguf_string(&mut b, "llama");
        gguf_string(&mut b, "llama.block_count");
        b.extend(4u32.to_le_bytes());
        b.extend(32u32.to_le_bytes());
        gguf_string(&mut b, "llama.embedding_length");
        b.extend(4u32.to_le_bytes());
        b.extend(4096u32.to_le_bytes());
        gguf_string(&mut b, "tokenizer.ggml.tokens");
        b.extend(9u32.to_le_bytes());
        b.extend(8u32.to_le_bytes());
        b.extend(5u64.to_le_bytes());
        for w in ["a", "b", "c", "d", "e"] {
            gguf_string(&mut b, w);
        }
        for (name, kind) in [("token_embd.weight", 12u32), ("blk.0.attn_q.weight", 14)] {
            gguf_string(&mut b, name);
            b.extend(2u32.to_le_bytes());
            b.extend(4096u64.to_le_bytes());
            b.extend(10u64.to_le_bytes());
            b.extend(kind.to_le_bytes());
            b.extend(0u64.to_le_bytes());
        }
        let m = inspect(&temp("m.gguf", &b)).unwrap();
        assert_eq!(m.format, Format::Gguf);
        assert_eq!(m.metadata["general.architecture"], "llama");
        assert_eq!(m.metadata["tokenizer.ggml.tokens"], "[5] a, b, c, d, …");
        assert_eq!(m.tensors[1].dtype, "Q6_K");
        assert_eq!(m.parameters(), 81_920);
        let s = m.shape();
        assert_eq!((s.layers, s.hidden), (32, 4096));
    }

    /// A pickle of protocol 4 that calls `module.name` with a string.
    fn calling(module: &str, name: &str) -> Vec<u8> {
        let mut b = vec![0x80, 4];
        for s in [module, name] {
            b.push(0x8c);
            b.push(s.len() as u8);
            b.extend(s.as_bytes());
            b.push(0x94);
        }
        b.push(0x93);
        b.push(0x94);
        b.extend([0x8c, 2]);
        b.extend(b"ls");
        b.extend([0x94, 0x85, b'R', 0x94, b'.']);
        b
    }

    #[test]
    fn finds_what_a_pickle_would_run() {
        let bad = scan_pickle(&calling("posix", "system"));
        assert!(bad.complete);
        assert_eq!(bad.globals, ["posix.system"]);
        assert_eq!(bad.safety(), Safety::Dangerous(vec!["posix.system".into()]));
        // Protocol 0, with GLOBAL.
        let old = scan_pickle(b"cbuiltins\neval\n(S'1+1'\ntR.");
        assert_eq!(
            old.safety(),
            Safety::Dangerous(vec!["builtins.eval".into()])
        );
        // What torch.save writes.
        let usual = scan_pickle(&calling("torch._utils", "_rebuild_tensor_v2"));
        assert_eq!(usual.safety(), Safety::Usual);
        let own = scan_pickle(&calling("mymodel", "Net"));
        assert_eq!(own.safety(), Safety::Unknown(vec!["mymodel.Net".into()]));
        // Cut short: not known to be safe.
        let cut = &calling("torch._utils", "_rebuild_tensor_v2")[..10];
        assert_eq!(scan_pickle(cut).safety(), Safety::Unread);
        assert_eq!(verdict("subprocess.Popen"), Verdict::Dangerous);
        assert_eq!(verdict("collections.OrderedDict"), Verdict::Usual);
    }

    #[test]
    fn reads_the_pickle_inside_a_pytorch_zip() {
        // A stored ZIP with archive/data.pkl and one storage.
        let pkl = calling("os", "system");
        let mut zip = Vec::new();
        let mut central = Vec::new();
        let entries: [(&str, &[u8]); 2] = [("archive/data.pkl", &pkl), ("archive/data/0", &[1, 2])];
        for (name, data) in entries {
            let offset = zip.len() as u32;
            zip.extend([0x50, 0x4b, 3, 4, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            zip.extend((data.len() as u32).to_le_bytes());
            zip.extend((data.len() as u32).to_le_bytes());
            zip.extend((name.len() as u16).to_le_bytes());
            zip.extend(0u16.to_le_bytes());
            zip.extend(name.as_bytes());
            zip.extend(data);
            central.extend([
                0x50, 0x4b, 1, 2, 20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            ]);
            central.extend((data.len() as u32).to_le_bytes());
            central.extend((data.len() as u32).to_le_bytes());
            central.extend((name.len() as u16).to_le_bytes());
            central.extend([0u8; 12]);
            central.extend(offset.to_le_bytes());
            central.extend(name.as_bytes());
        }
        let dir = zip.len() as u32;
        zip.extend(&central);
        zip.extend([0x50, 0x4b, 5, 6, 0, 0, 0, 0, 2, 0, 2, 0]);
        zip.extend((central.len() as u32).to_le_bytes());
        zip.extend(dir.to_le_bytes());
        zip.extend([0, 0]);
        let m = inspect(&temp("model.pt", &zip)).unwrap();
        assert_eq!(m.format, Format::TorchZip);
        assert_eq!(m.globals, ["os.system"]);
        assert!(matches!(m.safety, Safety::Dangerous(_)));
        assert_eq!(m.metadata["storages"], "1");
    }

    #[test]
    fn writes_a_kit_with_its_name() {
        let dir = std::env::temp_dir().join(format!("vyron-kit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for kit in Kit::ALL {
            let d = dir.join(format!("{kit:?}"));
            let files = create(kit, &d, "helper-bot").unwrap();
            assert!(files.iter().any(|f| f.ends_with(kit.main())));
            for f in files {
                let text = std::fs::read_to_string(&f).unwrap();
                assert!(!text.contains("{name}"), "{}", f.display());
            }
            assert!(create(kit, &d, "again").is_err(), "never over files");
        }
        let modelfile = std::fs::read_to_string(dir.join("Ollama").join("Modelfile")).unwrap();
        assert!(modelfile.contains("ollama create helper-bot -f Modelfile"));
        assert_eq!(model_name("  My Model 2! "), "my-model-2");
        // Its folder must open on every system.
        assert_eq!(model_name("AUX"), "model-aux");
    }

    #[test]
    fn tells_the_memory_a_model_needs() {
        let s = Shape {
            parameters: 8.0e9,
            layers: 32,
            hidden: 4096,
            kv_ratio: 0.25,
            context: 8192,
        };
        let q4 = inference(&s, Precision::Q4, 8192);
        assert!((q4.weights / 1e9 - 4.5).abs() < 0.01);
        // 2 × 32 × 8192 × 4096 × 0.25 × 2 bytes = 1.07 GB.
        assert!((q4.extra / 1e9 - 1.07).abs() < 0.01, "{}", q4.extra);
        assert!(q4.total > q4.weights + q4.extra);
        let full = training(&s, Training::Full, 2048);
        let qlora = training(&s, Training::Qlora, 2048);
        assert!(
            full.total > 120e9 && qlora.total < 10e9,
            "{} {}",
            full.total,
            qlora.total
        );
        assert_eq!(parse_count("7b"), Some(7e9));
        assert_eq!(parse_count("1.5 B"), Some(1.5e9));
        assert_eq!(parse_count("350m"), Some(350e6));
        assert_eq!(parse_count("abc"), None);
        assert_eq!(count(7.24e9), "7.24 B");
        assert_eq!(human(4.5e9), "4.5 GB");
        assert_eq!(human(227_358.0), "227 KB");
        assert_eq!(human(350e6), "350 MB");
        assert_eq!(Precision::of_dtype("Q4_K"), Some(Precision::Q4));
        assert_eq!(Precision::of_dtype("BF16"), Some(Precision::F16));
    }
}
