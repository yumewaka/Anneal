use crate::error::{AppTestError, Result};
use image::DynamicImage;
use std::path::{Path, PathBuf};

/// スクリーンショットデータ
#[derive(Debug)]
pub struct Screenshot {
    pub image: DynamicImage,
    pub label: String,
}

impl Screenshot {
    pub fn new(image: DynamicImage, label: impl Into<String>) -> Self {
        Self {
            image,
            label: label.into(),
        }
    }

    /// スクリーンショットをファイルに保存
    pub fn save(&self, dir: &Path) -> Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let filename = format!(
            "{}_{}.png",
            sanitize_filename(&self.label),
            chrono::Utc::now().format("%Y%m%d_%H%M%S")
        );
        let path = dir.join(filename);
        self.image
            .save(&path)
            .map_err(|e| AppTestError::Screenshot(e.to_string()))?;
        tracing::info!("Screenshot saved: {}", path.display());
        Ok(path)
    }

    /// ラベル名で固定ファイル名として保存（ベースライン用）
    pub fn save_as(&self, dir: &Path, filename: &str) -> Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(format!("{}.png", sanitize_filename(filename)));
        self.image
            .save(&path)
            .map_err(|e| AppTestError::Screenshot(e.to_string()))?;
        Ok(path)
    }

    /// 2つのスクリーンショットを比較（ピクセル差分の割合を返す）
    pub fn compare(&self, other: &Screenshot) -> Result<f64> {
        let img1 = self.image.to_rgba8();
        let img2 = other.image.to_rgba8();

        if img1.dimensions() != img2.dimensions() {
            return Err(AppTestError::Screenshot(format!(
                "Image dimensions mismatch: {:?} vs {:?}",
                img1.dimensions(),
                img2.dimensions()
            )));
        }

        let total_pixels = (img1.width() * img1.height()) as f64;
        let diff_pixels = img1
            .pixels()
            .zip(img2.pixels())
            .filter(|(p1, p2)| p1 != p2)
            .count() as f64;

        Ok(diff_pixels / total_pixels)
    }
}

/// スクリーンショットのベースライン管理
#[derive(Debug, Clone)]
pub struct BaselineManager {
    baseline_dir: PathBuf,
    threshold: f64,
    update_baseline: bool,
}

impl BaselineManager {
    pub fn new(baseline_dir: PathBuf, threshold: f64, update_baseline: bool) -> Self {
        Self {
            baseline_dir,
            threshold,
            update_baseline,
        }
    }

    pub fn from_config(config: &crate::config::BaselineConfig) -> Self {
        Self::new(
            config.baseline_dir.clone(),
            config.threshold,
            config.update_baseline,
        )
    }

    /// ベースラインと比較。ベースラインがなければ新規保存。
    /// 戻り値: (合格したか, 差分率, ベースラインパス)
    pub fn compare_or_create(
        &self,
        screenshot: &Screenshot,
        label: &str,
    ) -> Result<BaselineResult> {
        let baseline_path = self
            .baseline_dir
            .join(format!("{}.png", sanitize_filename(label)));

        if baseline_path.exists() && !self.update_baseline {
            // 既存ベースラインと比較
            let baseline_image = image::open(&baseline_path)
                .map_err(|e| AppTestError::Screenshot(e.to_string()))?;
            let baseline = Screenshot::new(baseline_image, format!("{}_baseline", label));

            let diff = screenshot.compare(&baseline)?;
            let passed = diff <= self.threshold;

            // 差分画像を保存
            if !passed {
                let diff_dir = self.baseline_dir.join("diffs");
                screenshot.save(&diff_dir)?;
            }

            tracing::info!(
                "Baseline comparison '{}': diff={:.4}% threshold={:.4}% -> {}",
                label,
                diff * 100.0,
                self.threshold * 100.0,
                if passed { "PASS" } else { "FAIL" }
            );

            Ok(BaselineResult {
                passed,
                diff_ratio: diff,
                baseline_path,
                is_new: false,
            })
        } else {
            // 新規ベースラインとして保存
            screenshot.save_as(&self.baseline_dir, label)?;
            tracing::info!("New baseline saved: {}", baseline_path.display());

            Ok(BaselineResult {
                passed: true,
                diff_ratio: 0.0,
                baseline_path,
                is_new: true,
            })
        }
    }
}

#[derive(Debug)]
pub struct BaselineResult {
    pub passed: bool,
    pub diff_ratio: f64,
    pub baseline_path: PathBuf,
    pub is_new: bool,
}

/// ベースライン比較の結果を TestOutcome 判定に変換するヘルパー。
/// 失敗時にエラーを返す。成功・新規の場合は Ok(())。
pub fn check_baseline(
    bm: &BaselineManager,
    screenshot: &Screenshot,
    label: &str,
) -> Result<()> {
    let br = bm.compare_or_create(screenshot, label)?;
    if !br.passed {
        return Err(AppTestError::Screenshot(format!(
            "Baseline mismatch for '{}': diff={:.2}%",
            label,
            br.diff_ratio * 100.0
        )));
    }
    Ok(())
}

/// スクリーンショット保存（失敗時はログ警告を出力、パスを返す）
pub fn save_screenshot(
    screenshot: &Screenshot,
    dir: &std::path::Path,
    screenshots: &mut Vec<PathBuf>,
) {
    match screenshot.save(dir) {
        Ok(path) => screenshots.push(path),
        Err(e) => tracing::warn!("Failed to save screenshot '{}': {}", screenshot.label, e),
    }
}

fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}
