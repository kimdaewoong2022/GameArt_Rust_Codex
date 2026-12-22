use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::{Error, Result, paths::check_id};

fn zero(value: &u8) -> bool {
    *value == 0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Style {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style_reference_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_style_reference_id: Option<String>,
    #[serde(default, skip_serializing_if = "zero")]
    pub palette_strength: u8,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub use_style_swatches: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub technique: String,
    pub palette: String,
    pub line: String,
    pub detail: String,
    pub lighting: String,
    pub exclusions: String,
}

impl Style {
    /// In a pair the character plate comes first, followed by the environment.
    pub fn style_reference_ids(&self) -> impl Iterator<Item = &str> {
        self.style_reference_id
            .as_deref()
            .into_iter()
            .chain(self.secondary_style_reference_id.as_deref())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectInput {
    pub name: String,
    pub genre: String,
    pub aspect: String,
    pub style: Style,
}

impl ProjectInput {
    pub(super) fn validate(&self) -> Result<()> {
        for rid in self.style.style_reference_ids() {
            check_id(rid)?;
        }
        if self.style.palette_strength > 100 {
            return Err(Error::Invalid(
                "팔레트 보정 강도는 0~100 사이로 지정하세요.",
            ));
        }
        if self.style.use_style_swatches && self.style.secondary_style_reference_id.is_none() {
            return Err(Error::Invalid(
                "화풍 표본을 사용하려면 캐릭터와 배경의 화풍 이미지를 모두 선택하세요.",
            ));
        }
        if self.style.style_reference_id.is_none()
            && (self.style.secondary_style_reference_id.is_some()
                || self.style.palette_strength > 0)
        {
            return Err(Error::Invalid("기준 화풍 이미지를 먼저 선택하세요."));
        }
        if self.style.secondary_style_reference_id.is_some()
            && self.style.secondary_style_reference_id == self.style.style_reference_id
        {
            return Err(Error::Invalid(
                "캐릭터와 배경의 화풍 이미지를 서로 다르게 선택하세요.",
            ));
        }
        if self.name.trim().is_empty() {
            return Err(Error::Invalid("프로젝트 이름을 입력하세요."));
        }
        let fields = [
            &self.name,
            &self.genre,
            &self.aspect,
            &self.style.technique,
            &self.style.palette,
            &self.style.line,
            &self.style.detail,
            &self.style.lighting,
            &self.style.exclusions,
        ];
        if fields.iter().any(|s| s.chars().count() > 1000) {
            return Err(Error::Invalid(
                "프로젝트 설정은 항목당 1,000자까지 저장할 수 있습니다.",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub genre: String,
    pub aspect: String,
    pub style: Style,
    pub version: u32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reference {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub sha256: String,
    pub rights_confirmed: bool,
    pub created_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_job_id: Option<String>,
}

/// Square in the original, orientation-normalized reference (pixel coordinates).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PortraitCrop {
    pub x: u32,
    pub y: u32,
    pub size: u32,
}

impl PortraitCrop {
    pub fn fits(self, width: u32, height: u32) -> bool {
        (64..=width.min(height)).contains(&self.size)
            && self.x <= width - self.size
            && self.y <= height - self.size
    }
}

/// Ellipse in thousandths of the cropped portrait, independent of output size.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FaceMask {
    pub cx: u32,
    pub cy: u32,
    pub rx: u32,
    pub ry: u32,
}

impl FaceMask {
    pub fn valid(self) -> bool {
        [(self.cx, self.rx), (self.cy, self.ry)]
            .into_iter()
            .all(|(center, radius)| {
                (30..=500).contains(&radius) && (radius..=1000 - radius).contains(&center)
            })
    }
}

pub const MAX_REAR_PATCHES: usize = 6;

/// Rectangle in thousandths of the full front reference before mirroring.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RearPatch {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// The face always uses pixel coordinates of the full-body anchor. Optional
/// outfit regions are in thousandths of that same image, like rear patches.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Identity {
    pub mode: String,
    pub face: PortraitCrop,
    pub anchor_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub regions: Vec<RearPatch>,
}

impl RearPatch {
    pub fn valid(self) -> bool {
        [(self.x, self.w), (self.y, self.h)]
            .into_iter()
            .all(|(start, size)| (10..=1000).contains(&size) && start <= 1000 - size)
    }
}

/// Allow up to 3% deviation for rounding to supported output dimensions.
pub fn rear_aspect_fits(
    source_width: u32,
    source_height: u32,
    out_width: u32,
    out_height: u32,
) -> bool {
    let source = u128::from(source_width) * u128::from(out_height);
    let target = u128::from(out_width) * u128::from(source_height);
    source > 0 && source.abs_diff(target) * 100 <= source * 3
}

// This order also defines the stable retry offset, including when equipment
// causes the planner to split the three full-body views into separate batches.
pub const CHARACTER_VIEWS: [&str; 6] = [
    "Full-body front view, facing the viewer.",
    "Full-body profile showing the character's own left side.",
    "Full-body rear view, facing away from the viewer.",
    "Head and shoulders portrait with a gentle smile.",
    "Head and shoulders portrait with a surprised expression.",
    "Head and shoulders portrait with a serious frown.",
];

pub fn is_portrait_view(view: &str) -> bool {
    view.trim() == "Head and shoulders portrait, a neutral expression."
        || CHARACTER_VIEWS[3..].contains(&view.trim())
}

pub fn is_rear_view(view: &str) -> bool {
    view.trim() == CHARACTER_VIEWS[2]
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Batch {
    // Keep the serialized form of existing recipes byte-identical when disabled.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub project_style: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub low_memory: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mirror_rear: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rear_patches: Vec<RearPatch>,
    pub batch_id: String,
    pub version: u32,
    pub kind: String,
    pub mode: String,
    pub prompt: String,
    pub width: u32,
    pub height: u32,
    pub views: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portrait_crop: Option<PortraitCrop>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face_mask: Option<FaceMask>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<Identity>,
    pub seeds: Vec<String>,
    pub excluded: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trend_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_job_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision_of: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub locks: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub scene: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Combo {
    pub index: u32,
    pub view: String,
    pub seed: String,
    pub prompt: String,
    pub selected: bool,
}

/// Enumerate before filtering. The ordinal is stable across selection changes.
pub fn preview_batch(batch: &Batch) -> Result<Vec<Combo>> {
    if batch.project_style {
        return Err(Error::Invalid(
            "프로젝트 스타일을 적용하려면 프로젝트에서 미리보기를 실행하세요.",
        ));
    }
    compose_batch(batch, None, None)
}

pub(super) fn compose_batch(
    batch: &Batch,
    feedback: Option<&ReviewInput>,
    style: Option<&Style>,
) -> Result<Vec<Combo>> {
    check_id(&batch.batch_id)?;
    if let Some(id) = &batch.reference_id {
        check_id(id)?;
    }
    let mut trends = HashSet::new();
    for id in &batch.trend_ids {
        check_id(id)?;
        if !trends.insert(id) {
            return Err(Error::Invalid("같은 트렌드를 중복 선택할 수 없습니다."));
        }
    }
    if batch.version == 0
        || !matches!(batch.kind.as_str(), "character" | "background")
        || !matches!(batch.mode.as_str(), "simulation" | "real")
    {
        return Err(Error::Invalid(
            "스타일 버전, 작업 종류 또는 실행 모드를 확인하세요.",
        ));
    }
    if ![batch.width, batch.height]
        .into_iter()
        .all(|size| (512..=1536).contains(&size) && size % 16 == 0)
        || batch.width * batch.height > 1_572_864
    {
        return Err(Error::Invalid(
            "가로·세로는 512~1536 사이의 16 배수, 면적은 1,572,864픽셀 이하여야 합니다.",
        ));
    }
    let count = batch.views.len().saturating_mul(batch.seeds.len());
    if !(1..=100).contains(&count) {
        return Err(Error::Invalid("한 번에 1~100개의 조합을 만들 수 있습니다."));
    }
    let mut seeds = HashSet::new();
    for seed in &batch.seeds {
        if !seed.parse::<u64>().is_ok_and(|n| n.to_string() == *seed) || !seeds.insert(seed) {
            return Err(Error::Invalid(
                "시드에 중복 없는 64비트 부호 없는 정수의 10진 표기를 사용하세요.",
            ));
        }
    }
    let mut excluded = HashSet::new();
    for &i in &batch.excluded {
        if i as usize >= count || !excluded.insert(i) {
            return Err(Error::Invalid("제외한 조합의 번호를 확인하세요."));
        }
    }
    // Extract any old labelled style lines before a lock, view or portrait
    // instruction changes their sentence boundaries. Never edit the recipe.
    let normalized;
    let batch = if let Some(style) = style
        && let std::borrow::Cow::Owned(prompt) = style.without_directives(&batch.prompt)?
    {
        normalized = Batch {
            prompt,
            ..batch.clone()
        };
        &normalized
    } else {
        batch
    };
    if let Some(identity) = &batch.identity {
        identity.validate(batch)?;
    }
    let base = crate::lineage::prompt(batch, feedback)?;
    if batch.mirror_rear
        && (batch.reference_id.is_none()
            || batch.kind != "character"
            || !batch.views.iter().any(|v| is_rear_view(v)))
    {
        return Err(Error::Invalid(
            "후면 좌우 보정은 참조 이미지가 있는 캐릭터 후면에만 사용하세요.",
        ));
    }
    if !batch.rear_patches.is_empty()
        && (!batch.mirror_rear
            || batch.rear_patches.len() > MAX_REAR_PATCHES
            || batch.rear_patches.iter().any(|patch| !patch.valid()))
    {
        return Err(Error::Invalid(
            "후면 참조 좌우 반전을 켜고 원본 안에서 보존할 영역을 6개까지 지정하세요.",
        ));
    }
    if let Some(crop) = batch.portrait_crop
        && (batch.reference_id.is_none()
            || batch.kind != "character"
            || !batch.views.iter().any(|v| is_portrait_view(v))
            || !crop.fits(crate::MAX_REFERENCE_AXIS, crate::MAX_REFERENCE_AXIS))
    {
        return Err(Error::Invalid(
            "얼굴 참조 영역은 참조 이미지가 있는 캐릭터 초상화와 표정에만 사용하세요.",
        ));
    }
    if let Some(mask) = batch.face_mask
        && (batch.portrait_crop.is_none() || batch.width != batch.height || !mask.valid())
    {
        return Err(Error::Invalid(
            "얼굴 마스크는 정사각형 출력에서 얼굴·어깨 참조 영역 안에 지정하세요.",
        ));
    }
    let mut result = Vec::with_capacity(count);
    let mut views = HashSet::new();
    for view in batch.views.iter().map(|s| s.trim()) {
        if view.chars().count() > 300 || !views.insert(view) {
            return Err(Error::Invalid(
                "변형 문구는 중복 없이 300자 이내로 입력하세요.",
            ));
        }
        let mut prompt = crate::character::compose(batch, view, &base, feedback)?;
        if let Some(style) = style {
            prompt = style.apply_to_prompt(&prompt)?;
            if style.style_reference_id.is_some() {
                let direction = crate::style::image_direction(batch, style);
                prompt = format!("{direction}\n{prompt}");
            }
        }
        if base.is_empty() || prompt.chars().count() > 4000 {
            return Err(Error::Invalid(
                "프로젝트 스타일과 변형 문구를 포함해 1~4,000자로 프롬프트를 입력하세요.",
            ));
        }
        for seed in &batch.seeds {
            let index = result.len() as u32;
            result.push(Combo {
                index,
                view: view.to_owned(),
                seed: seed.clone(),
                prompt: prompt.clone(),
                selected: !excluded.contains(&index),
            });
        }
    }
    Ok(result)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Output {
    pub sha256: String,
    pub width: u32,
    pub height: u32,
    pub model_hash: String,
    pub graph_hash: String,
    pub server_version: String,
    pub elapsed_ms: u64,
}

impl Output {
    pub(super) fn validate(&self, job: &Job) -> Result<()> {
        if self.width != job.width
            || self.height != job.height
            || self.server_version.trim().is_empty()
            || [&self.sha256, &self.model_hash, &self.graph_hash]
                .iter()
                .any(|s| s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(Error::Invalid(
                "결과 해상도와 해시, 서버 버전을 확인하세요.",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub stage: String,
    pub done: u32,
    pub total: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style_reference_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_style_reference_id: Option<String>,
    #[serde(default, skip_serializing_if = "zero")]
    pub palette_strength: u8,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub use_style_swatches: bool,
    #[serde(default)]
    pub project_style: bool,
    #[serde(default)]
    pub low_memory: bool,
    #[serde(default)]
    pub mirror_rear: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rear_patches: Vec<RearPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portrait_crop: Option<PortraitCrop>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face_mask: Option<FaceMask>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<Identity>,
    /// Detected square in the output PNG, in output pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_match: Option<PortraitCrop>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_score: Option<u32>,
    pub id: String,
    pub batch_id: String,
    pub version: u32,
    pub kind: String,
    pub mode: String,
    pub view: String,
    pub seed: String,
    pub prompt: String,
    pub width: u32,
    pub height: u32,
    pub state: String,
    pub sequence: u32,
    pub attempt: u32,
    pub error: Option<String>,
    pub created_at: u64,
    pub output: Option<Output>,
    #[serde(default)]
    pub cancel_requested: bool,
    #[serde(default)]
    pub progress: Option<Progress>,
    #[serde(default)]
    pub timings: std::collections::BTreeMap<String, u64>,
    #[serde(default)]
    pub reduced_from: Option<String>,
    #[serde(default)]
    pub latest_review_status: Option<String>,
    #[serde(default)]
    pub trashed_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_of: Option<String>,
    #[serde(default)]
    pub trend_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_id: Option<String>,
    #[serde(default)]
    pub base_prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_job_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision_of: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub locks: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub scene: BTreeMap<String, String>,
}

impl Job {
    pub fn style_reference_ids(&self) -> impl Iterator<Item = &str> {
        self.style_reference_id
            .as_deref()
            .into_iter()
            .chain(self.secondary_style_reference_id.as_deref())
    }

    /// The same registered image may supply both subject and style.
    pub fn reference_ids(&self) -> impl Iterator<Item = &str> {
        let content = self.reference_id.as_deref();
        let style = self
            .style_reference_ids()
            .filter(move |rid| Some(*rid) != content);
        content.into_iter().chain(style)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReductionOffer {
    pub job_id: String,
    pub width: u32,
    pub height: u32,
    pub count: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub project: Project,
    pub paused: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reduction_offer: Option<ReductionOffer>,
    pub jobs: Vec<Job>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReviewInput {
    pub status: String,
    pub checklist: Vec<String>,
    pub notes: String,
    pub actor: String,
}

impl ReviewInput {
    pub(super) fn validate(&self) -> Result<()> {
        if self.actor.trim().is_empty() || self.actor.chars().count() > 100 {
            return Err(Error::Invalid("검수자 이름을 1~100자로 입력하세요."));
        }
        if self.notes.chars().count() > 4000
            || self.checklist.len() > 100
            || self
                .checklist
                .iter()
                .any(|s| s.trim().is_empty() || s.chars().count() > 300)
        {
            return Err(Error::Invalid("검수 항목과 사유를 확인하세요."));
        }
        match self.status.as_str() {
            "approved" if self.checklist.is_empty() => {
                Err(Error::Invalid("채택하려면 한 항목 이상 확인하세요."))
            }
            "revision" | "rejected" if self.notes.trim().is_empty() => {
                Err(Error::Invalid("수정 또는 반려 사유를 입력하세요."))
            }
            "approved" | "revision" | "rejected" => Ok(()),
            _ => Err(Error::Invalid("검수 결과를 확인하세요.")),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    #[serde(flatten)]
    pub input: ReviewInput,
    pub created_at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TrendInput {
    pub url: String,
    pub published_at: Option<String>,
    pub summary: String,
    pub features: String,
    pub usage: String,
    pub evidence: String,
}

impl TrendInput {
    pub(super) fn validate(&self) -> Result<()> {
        // Registration stores references only. URLs are never fetched.
        if self.url.len() > 4096
            || self.url.chars().any(char::is_whitespace)
            || !url::Url::parse(&self.url).is_ok_and(|u| {
                matches!(u.scheme(), "http" | "https")
                    && u.has_host()
                    && u.username().is_empty()
                    && u.password().is_none()
            })
        {
            return Err(Error::Invalid(
                "인증 정보가 없는 HTTP 또는 HTTPS 출처 주소를 입력하세요.",
            ));
        }
        if let Some(date) = &self.published_at
            && (date.len() != 10 || chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_err())
        {
            return Err(Error::Invalid(
                "발행일을 YYYY-MM-DD 형식으로 입력하거나 미상으로 두세요.",
            ));
        }
        if [&self.summary, &self.features, &self.usage, &self.evidence]
            .iter()
            .any(|s| s.trim().is_empty() || s.chars().count() > 4000)
        {
            return Err(Error::Invalid(
                "요약, 관찰한 특성, 용도, 사용 근거를 각각 1~4,000자로 입력하세요.",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trend {
    pub id: String,
    #[serde(flatten)]
    pub input: TrendInput,
    pub collected_at: u64,
}
