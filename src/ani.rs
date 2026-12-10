//! Reads the timing of an animated cursor (.ani).
//!
//! Windows draws the individual steps (`DrawIconEx` with a step index) but has
//! no documented API that reports how many steps a cursor has or how long each
//! one is shown. Both live in the RIFF header, so only that part is read here.

const JIFFY_MS: u32 = 1000 / 60;
const MAX_STEPS: u32 = 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timing {
    /// Display time of each animation step in milliseconds.
    pub step_ms: Vec<u32>,
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

/// True when the data starts like an animated cursor.
pub fn is_ani(data: &[u8]) -> bool {
    data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"ACON"
}

/// Returns `None` for data that is not a well-formed animated cursor header.
pub fn timing(data: &[u8]) -> Option<Timing> {
    if !is_ani(data) {
        return None;
    }
    let riff_end = (u32_at(data, 4)? as usize).checked_add(8)?.min(data.len());

    let mut header: Option<(u32, u32)> = None; // (steps, default rate in jiffies)
    let mut rates: Option<Vec<u32>> = None;

    let mut pos = 12;
    while pos + 8 <= riff_end {
        let id = &data[pos..pos + 4];
        let size = u32_at(data, pos + 4)? as usize;
        let body = pos + 8;
        let end = body.checked_add(size)?;
        if end > riff_end {
            return None;
        }
        match id {
            b"anih" => {
                if size < 36 || u32_at(data, body)? < 36 {
                    return None;
                }
                let frames = u32_at(data, body + 4)?;
                let steps = u32_at(data, body + 8)?;
                let rate = u32_at(data, body + 28)?;
                let steps = if steps == 0 { frames } else { steps };
                header = Some((steps, rate));
            }
            b"rate" => {
                let values = (0..size / 4)
                    .map(|i| u32_at(data, body + i * 4))
                    .collect::<Option<_>>()?;
                rates = Some(values);
            }
            _ => {}
        }
        // Chunks are padded to an even size.
        pos = end + (size & 1);
    }

    let (steps, default_rate) = header?;
    if steps == 0 || steps > MAX_STEPS {
        return None;
    }
    let to_ms = |jiffies: u32| jiffies.max(1).saturating_mul(JIFFY_MS);
    let step_ms = match rates {
        Some(r) if r.len() >= steps as usize => r[..steps as usize].iter().map(|&j| to_ms(j)).collect(),
        _ => vec![to_ms(default_rate); steps as usize],
    };
    Some(Timing { step_ms })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Minimal animated cursor container with the given frame payloads.
    pub(crate) fn build_ani(frames: &[Vec<u8>], rate: u32, rates: Option<&[u32]>) -> Vec<u8> {
        fn chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
            let mut c = id.to_vec();
            c.extend((body.len() as u32).to_le_bytes());
            c.extend(body);
            if body.len() % 2 == 1 {
                c.push(0);
            }
            c
        }
        let n = frames.len() as u32;
        let mut anih = Vec::new();
        for v in [36, n, n, 0, 0, 0, 0, rate, 1u32] {
            anih.extend(v.to_le_bytes());
        }
        let mut body = b"ACON".to_vec();
        body.extend(chunk(b"anih", &anih));
        if let Some(r) = rates {
            let bytes: Vec<u8> = r.iter().flat_map(|v| v.to_le_bytes()).collect();
            body.extend(chunk(b"rate", &bytes));
        }
        let mut list = b"fram".to_vec();
        for f in frames {
            list.extend(chunk(b"icon", f));
        }
        body.extend(chunk(b"LIST", &list));
        let mut out = b"RIFF".to_vec();
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
        out
    }

    #[test]
    fn reads_default_rate() {
        let data = build_ani(&[vec![1, 2, 3], vec![4, 5, 6]], 6, None);
        assert!(is_ani(&data));
        assert_eq!(timing(&data), Some(Timing { step_ms: vec![96, 96] }));
    }

    #[test]
    fn reads_per_step_rates() {
        let data = build_ani(&[vec![0; 4], vec![0; 4], vec![0; 4]], 6, Some(&[1, 2, 0]));
        // A zero rate is shown for one jiffy instead of being skipped.
        assert_eq!(
            timing(&data),
            Some(Timing {
                step_ms: vec![16, 32, 16]
            })
        );
    }

    #[test]
    fn rejects_non_ani_and_damaged_data() {
        assert_eq!(timing(b"not a cursor"), None);
        let data = build_ani(&[vec![0; 4]], 6, None);
        // Truncated inside the header chunk.
        assert_eq!(timing(&data[..30]), None);
        // Chunk size pointing past the end.
        let mut bad = data.clone();
        bad[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(timing(&bad), None);
        // Zero steps.
        let empty = build_ani(&[], 6, None);
        assert_eq!(timing(&empty), None);
    }
}
