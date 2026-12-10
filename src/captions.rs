use std::io::{Result, Write};

pub const RATE: usize = 16_000;
const FRAME: usize = 640;

pub fn write_cues(
    output: &mut impl Write,
    ids: &[i64],
    vocab: &[String],
    offset: usize,
    length: usize,
    count: &mut usize,
) -> Result<()> {
    let mut cue = Vec::<&str>::new();
    let mut start = 0;
    let mut end = 0;
    let mut previous = 0;

    for (frame, &id) in ids.iter().enumerate() {
        let position = frame * FRAME;
        if position >= length {
            break;
        }
        let changed = id != previous;
        previous = id;
        let Some(token) = usize::try_from(id).ok().and_then(|index| vocab.get(index)) else {
            continue;
        };
        if id == 0 || token.is_empty() || (token.starts_with('<') && token.ends_with('>')) {
            continue;
        }
        if changed {
            if !cue.is_empty()
                && (position.saturating_sub(end) >= RATE * 4 / 5
                    || position - start >= 5 * RATE
                    || cue.len() >= 20)
            {
                write_cue(output, count, offset + start, offset + end, &cue)?;
                cue.clear();
            }
            if cue.is_empty() {
                start = position;
            }
            cue.push(token);
        }
        end = (position + FRAME).min(length);
    }
    if !cue.is_empty() {
        write_cue(output, count, offset + start, offset + end, &cue)?;
    }
    Ok(())
}

fn write_cue(
    output: &mut impl Write,
    count: &mut usize,
    start: usize,
    end: usize,
    tokens: &[&str],
) -> Result<()> {
    *count += 1;
    let text: String = tokens
        .iter()
        .flat_map(|token| token.chars())
        .filter(|ch| !ch.is_whitespace() && *ch != '\u{200b}')
        .collect();
    writeln!(
        output,
        "{}\r\n{} --> {}\r\n{}\r\n\r",
        count,
        timestamp(start),
        timestamp(end),
        text
    )?;
    Ok(())
}

fn timestamp(samples: usize) -> String {
    let ms = samples / (RATE / 1000);
    format!(
        "{:02}:{:02}:{:02},{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapses_ctc_runs_and_splits_at_a_pause() {
        let mut ids = vec![1, 1, 0, 1];
        ids.resize(40, 0);
        ids.push(2);
        let mut output = Vec::new();
        let mut count = 0;
        let vocab = [
            "<blank>".into(),
            " မြန်\u{200b}".into(),
            "\u{00a0}မာ\t".into(),
        ];
        write_cues(&mut output, &ids, &vocab, RATE, 2 * RATE, &mut count).unwrap();
        assert_eq!(count, 2);
        assert_eq!(String::from_utf8(output).unwrap(),
            "1\r\n00:00:01,000 --> 00:00:01,160\r\nမြန်မြန်\r\n\r\n2\r\n00:00:02,600 --> 00:00:02,640\r\nမာ\r\n\r\n");
    }
}
