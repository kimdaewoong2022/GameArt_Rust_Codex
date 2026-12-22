use std::borrow::Cow;

use rusqlite::{Connection, OptionalExtension, params};

use crate::{Error, ProjectInput, Reference, Result, Studio, Style};

// Style references come last, after the optional content and face images.
const IMAGE_DIRECTIONS: [&str; 3] = [
    "Create a new illustration in the art style of Image 1. Borrow only the brushwork, outlines, color relationships and shading. Use the subject and composition described below.",
    "Use Image 2 only for brushwork, outlines, color relationships and shading. Keep the subject and composition instructions for Image 1.",
    "Use Image 3 only for brushwork, outlines, color relationships and shading. Keep the subject and composition instructions for Image 1.",
];

const PAIRED_DIRECTIONS: [&str; 3] = [
    "Create a new illustration. Use Image 1 (character) and Image 2 (environment) together only for their shared linework, brush texture, colors and shading. Draw only the subject and composition described below.",
    "Use Image 2 (character) and Image 3 (environment) together only for their shared linework, brush texture, colors and shading. Keep the subject and composition instructions for Image 1.",
    "Use Image 3 (character) and Image 4 (environment) together only for their shared linework, brush texture, colors and shading. Keep the subject and face instructions for Images 1 and 2.",
];

const SWATCH_DIRECTIONS: [&str; 3] = [
    "Paint one entirely new continuous illustration. The two style studies in Images 1 and 2 are only samples of paper, line quality, brushwork and color. Use the following subject and layout.",
    "Paint one continuous illustration. The two style studies in Images 2 and 3 are only samples of paper, line quality, brushwork and color. Keep the subject and composition instructions for Image 1.",
    "Paint one continuous illustration. The two style studies in Images 3 and 4 are only samples of paper, line quality, brushwork and color. Keep the subject and face instructions for Images 1 and 2.",
];

pub(super) fn image_direction(batch: &crate::Batch, style: &Style) -> &'static str {
    let extra_face = batch
        .identity
        .as_ref()
        .is_some_and(|edit| edit.mode != "expression");
    let directions = if style.use_style_swatches {
        &SWATCH_DIRECTIONS
    } else if style.secondary_style_reference_id.is_some() {
        &PAIRED_DIRECTIONS
    } else {
        &IMAGE_DIRECTIONS
    };
    directions[usize::from(batch.reference_id.is_some()) + usize::from(extra_face)]
}

fn negated(prefix: &str) -> bool {
    prefix
        .rsplit(['.', ';', '!', '?', '\n'])
        .next()
        .unwrap_or_default()
        .rsplit(|c: char| !c.is_alphanumeric())
        .take_while(|w| !matches!(*w, "but" | "instead"))
        .any(|w| {
            matches!(
                w,
                "no" | "not" | "never" | "without" | "avoid" | "exclude" | "excluding"
            )
        })
}

// Model output can put an instruction in another field even when its style
// field is locked. Match familiar rendering directions, not individual colors
// or materials such as a watercolor shop or a sculptor's lump of clay.
fn competing_technique(technique: &str, text: &str) -> bool {
    const MEDIA: &[&[&str]] = &[
        &["gouache", "과슈"],
        &["cel shading", "cel shaded", "셀 셰이딩"],
        &["ink wash", "tapered ink strokes", "수묵"],
        &["clay miniature", "점토 미니어처"],
        &["low poly", "로우 폴리"],
        &["woodcut", "목판화"],
        &["watercolor", "watercolour", "수채화"],
        &["pixel art", "픽셀 아트"],
        &["photorealism", "photorealistic", "실사풍"],
    ];
    let selected = technique.to_ascii_lowercase().replace('-', " ");
    let prompt = text.to_ascii_lowercase().replace('-', " ");
    for names in MEDIA {
        if names.iter().any(|name| selected.contains(name)) {
            continue;
        }
        for name in *names {
            for (pos, _) in prompt.match_indices(name) {
                let before = &prompt[..pos];
                let after = &prompt[pos + name.len()..];
                if before.ends_with(char::is_alphanumeric)
                    || after.starts_with(char::is_alphanumeric)
                    || negated(before)
                {
                    continue;
                }
                if matches!(*name, "watercolor" | "watercolour" | "gouache" | "woodcut")
                    && !matches!(
                        after
                            .trim_start()
                            .split(|c: char| !c.is_alphabetic())
                            .next(),
                        Some(
                            "style"
                                | "painting"
                                | "illustration"
                                | "strokes"
                                | "washes"
                                | "contours"
                        )
                    )
                    && !before.ends_with("in ")
                {
                    continue;
                }
                return true;
            }
        }
    }
    false
}

impl Studio {
    pub fn style_at(&self, pid: &str, version: u32) -> Result<Style> {
        revision(&self.connection(pid)?, pid, version)
    }
}

pub(super) fn revision(conn: &Connection, pid: &str, version: u32) -> Result<Style> {
    let json: String = conn
        .query_row(
            "SELECT input_json FROM style_revisions WHERE project_id=?1 AND version=?2",
            params![pid, version],
            |row| row.get(0),
        )
        .optional()?
        .ok_or(Error::Invalid("이 프로젝트에 해당 스타일 버전이 없습니다."))?;
    let input = serde_json::from_str::<ProjectInput>(&json)?;
    input.validate()?;
    Ok(input.style)
}

impl Style {
    // Two separate registrations can contain the same underlying PNG. Do not
    // count that as a pair, even when loading an older saved revision.
    pub(super) fn confirmed_images(&self, conn: &Connection) -> Result<Vec<Reference>> {
        let images = self
            .style_reference_ids()
            .map(|rid| crate::references::confirmed(conn, rid))
            .collect::<Result<Vec<_>>>()?;
        if let [a, b] = &images[..]
            && a.sha256 == b.sha256
        {
            return Err(Error::Invalid(
                "캐릭터와 배경의 화풍 이미지가 동일합니다. 다른 그림을 선택하세요.",
            ));
        }
        Ok(images)
    }

    fn fields(&self) -> impl Iterator<Item = (&'static str, &'static str, &str)> {
        [
            ("Art style:", "아트 스타일", self.technique.trim()),
            ("Color palette:", "색상 팔레트", self.palette.trim()),
            ("Line weight:", "선 굵기", self.line.trim()),
            ("Lighting:", "광원", self.lighting.trim()),
            ("Level of detail:", "묘사 밀도", self.detail.trim()),
            ("Avoid:", "제외 요소", self.exclusions.trim()),
        ]
        .into_iter()
        .filter(|(_, _, value)| !value.is_empty())
    }

    // Older drafts can contain all or part of the manually inserted style block.
    // Only extract matching, explicitly labelled directives from the working copy.
    // Keep the original wording and spacing in the stored recipe.
    fn without_labels<'a>(&self, text: &'a str) -> Result<Cow<'a, str>> {
        let mut body = Cow::Borrowed(text);
        if !text.contains(':') {
            return Ok(body);
        }
        for (label, name, value) in self.fields() {
            let lower = body.to_ascii_lowercase();
            let key = label.to_ascii_lowercase();
            let mut labels = lower.match_indices(&key).filter(|(i, _)| {
                let before = &lower[..*i];
                !before.ends_with(char::is_alphanumeric) && !negated(before)
            });
            let Some((start, _)) = labels.next() else {
                continue;
            };
            let tail = lower[start + label.len()..].trim_start();
            let expected = value.trim_end_matches('.').to_ascii_lowercase();
            let rest = tail
                .strip_prefix(&expected)
                .ok_or(Error::StyleConflict(name))?
                .trim_start_matches([' ', '\t']);
            if labels.next().is_some()
                || !(rest.is_empty() || rest.starts_with(['.', ';', '\r', '\n']))
            {
                return Err(Error::StyleConflict(name));
            }
            let end = lower.len() - rest.trim_start_matches(['.', ';', ' ', '\t']).len();
            body.to_mut().replace_range(start..end, "");
        }
        Ok(body)
    }

    // A former editor preset could also occur as a complete, unlabelled
    // sentence. Do not remove a medium mentioned within the subject.
    pub(super) fn without_directives<'a>(&self, text: &'a str) -> Result<Cow<'a, str>> {
        let mut body = self.without_labels(text)?;
        // Pasting a previous preview may carry a different image number.
        if self.style_reference_id.is_some() {
            while let Some(rest) = IMAGE_DIRECTIONS
                .iter()
                .chain(&PAIRED_DIRECTIONS)
                .chain(&SWATCH_DIRECTIONS)
                .find_map(|s| body.trim_start().strip_prefix(s))
            {
                body = Cow::Owned(rest.trim_start().to_owned());
            }
        }
        let technique = self.technique.trim().trim_end_matches('.');
        if technique.is_empty() {
            return Ok(body);
        }
        let lower = body.to_ascii_lowercase();
        let key = technique.to_ascii_lowercase();
        // Work backwards so removals never invalidate earlier byte offsets.
        for (start, _) in lower.rmatch_indices(&key) {
            let before = lower[..start].trim_end_matches([' ', '\t']);
            if !before.is_empty() && !before.ends_with(['.', '?', '!', '\r', '\n']) {
                continue;
            }
            let rest = lower[start + key.len()..].trim_start_matches([' ', '\t']);
            let tail = match rest.strip_prefix('.') {
                Some(next) if next.is_empty() || next.starts_with(char::is_whitespace) => {
                    next.trim_start_matches([' ', '\t'])
                }
                None if rest.is_empty() || rest.starts_with(['\r', '\n']) => rest,
                _ => continue,
            };
            body.to_mut()
                .replace_range(start..lower.len() - tail.len(), "");
        }
        Ok(body)
    }

    /// Screen model proposals for labelled conflicts and common style changes.
    /// Handwritten prompts only enforce the explicit project directives.
    pub fn check_prompt(&self, prompt: &str) -> Result<()> {
        let text = self.without_directives(prompt)?;
        if self.style_reference_id.is_some() {
            let lower = text.to_ascii_lowercase();
            for (label, name) in [
                ("art style:", "아트 스타일"),
                ("color palette:", "색상 팔레트"),
                ("lighting:", "광원"),
            ] {
                if lower.match_indices(label).any(|(i, _)| {
                    let before = &lower[..i];
                    !before.ends_with(char::is_alphanumeric) && !negated(before)
                }) {
                    return Err(Error::StyleConflict(name));
                }
            }
        }
        if (self.style_reference_id.is_some() || !self.technique.trim().is_empty())
            && competing_technique(&self.technique, &text)
        {
            return Err(Error::StyleConflict("아트 스타일"));
        }
        Ok(())
    }

    /// The generator receives one common block after the view-specific edit instructions.
    pub fn apply_to_prompt(&self, prompt: &str) -> Result<String> {
        let body = self.without_directives(prompt)?;
        let mut output = body.trim().to_owned();
        for (index, (label, _, value)) in self.fields().enumerate() {
            if index == 0 {
                if !output.is_empty() {
                    output.push('\n');
                }
            } else if output.ends_with('.') {
                output.push(' ');
            } else {
                output.push_str(". ");
            }
            output.push_str(label);
            output.push(' ');
            output.push_str(value);
        }
        Ok(output)
    }
}
