//! 用户点了什么以后做的事：切换方向、切换主题、选文件、预览、转换。

use crate::service::{self, AnnotationOverview, ConversionMode};
use crate::state::PdfXmlGuiApp;
use gpui_kit::component::{ActiveTheme, Theme, ThemeMode};
use gpui_kit::{Context, PathPromptOptions, Window};
use std::path::Path;

impl PdfXmlGuiApp {
    // 换一个转换方向。两个方向要选的不是同一批文件，所以三个输入框和预览都清空。
    pub(super) fn select_mode(
        &mut self,
        new_mode: ConversionMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mode == new_mode {
            return;
        }
        self.mode = new_mode;
        Self::set_input_value(&self.xfdf_path, "", window, cx);
        Self::set_input_value(&self.pdf_path, "", window, cx);
        Self::set_input_value(&self.output_dir, "", window, cx);
        self.overview = AnnotationOverview::default();
        self.error_message = None;
        self.status_message = match self.mode {
            ConversionMode::XfdfToPdf => "模式：XFDF + PDF → 合并输出 PDF".to_string(),
            ConversionMode::PdfToXfdf => "模式：PDF → 导出 XFDF".to_string(),
        };
        cx.notify();
    }

    // 深色和浅色来回切。
    pub(super) fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = if matches!(cx.theme().mode, ThemeMode::Dark) {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        Theme::change(next, Some(window), cx);
        cx.notify();
    }

    // 选一个 XFDF 文件。输出文件夹顺便换成它所在的文件夹。
    pub(super) fn browse_xfdf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Self::pick_path(
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("选择 XFDF 文件".into()),
            },
            window,
            cx,
            |this, path, window, cx| {
                let shown = path.display().to_string();
                Self::set_input_value(&this.xfdf_path, shown.clone(), window, cx);
                Self::set_input_value(&this.output_dir, parent_dir(path), window, cx);
                this.set_success(format!("已选择 XFDF：{}", shown), cx);
            },
        );
    }

    // 选一个 PDF 文件。输出文件夹顺便换成它所在的文件夹。
    pub(super) fn browse_pdf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Self::pick_path(
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("选择 PDF 文件".into()),
            },
            window,
            cx,
            |this, path, window, cx| {
                let shown = path.display().to_string();
                Self::set_input_value(&this.pdf_path, shown.clone(), window, cx);
                Self::set_input_value(&this.output_dir, parent_dir(path), window, cx);
                this.set_success(format!("已选择 PDF：{}", shown), cx);
            },
        );
    }

    // 选输出文件夹。
    pub(super) fn browse_output_dir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Self::pick_path(
            PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some("选择输出文件夹".into()),
            },
            window,
            cx,
            |this, path, window, cx| {
                let shown = path.display().to_string();
                Self::set_input_value(&this.output_dir, shown.clone(), window, cx);
                this.set_success(format!("已选择输出文件夹：{}", shown), cx);
            },
        );
    }

    // 弹出选路径的对话框，选定一个路径以后做 `apply` 这件事。取消对话框或出错时什么都不做。
    fn pick_path(
        options: PathPromptOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
        apply: fn(&mut Self, &Path, &mut Window, &mut Context<Self>),
    ) {
        let receiver = cx.prompt_for_paths(options);

        cx.spawn_in(window, async move |this, cx| {
            let paths = match receiver.await {
                Ok(Ok(Some(paths))) => paths,
                _ => return,
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };

            let _ = this.update_in(cx, |this, window, cx| apply(this, &path, window, cx));
        })
        .detach();
    }

    // 读输入文件，把注释的概览显示在右边。
    pub(super) fn load_annotations(&mut self, cx: &mut Context<Self>) {
        let input = match self.mode {
            ConversionMode::XfdfToPdf => Self::read_input(&self.xfdf_path, cx),
            ConversionMode::PdfToXfdf => Self::read_input(&self.pdf_path, cx),
        };
        if input.trim().is_empty() {
            self.set_error("请先选择输入文件", cx);
            return;
        }
        match service::load_annotation_overview(self.mode, Path::new(&input), self.settings) {
            Ok(overview) => {
                let total = overview.total_annotations;
                self.overview = overview;
                self.set_success(format!("已加载 {} 条注释", total), cx);
            }
            // `{:#}` 把整条错误链都打出来，不只是最外面那一句。
            Err(e) => self.set_error(format!("加载失败：{e:#}"), cx),
        }
    }

    // 开始转换。
    pub(super) fn convert(&mut self, cx: &mut Context<Self>) {
        let dir = Self::read_input(&self.output_dir, cx);
        if dir.trim().is_empty() {
            self.set_error("请先选择输出文件夹", cx);
            return;
        }

        let result = match self.mode {
            ConversionMode::XfdfToPdf => {
                let xfdf = Self::read_input(&self.xfdf_path, cx);
                let pdf = Self::read_input(&self.pdf_path, cx);
                if xfdf.trim().is_empty() {
                    self.set_error("请先选择 XFDF 文件", cx);
                    return;
                }
                if pdf.trim().is_empty() {
                    self.set_error("请先选择目标 PDF 文件", cx);
                    return;
                }
                let output = service::output_file_path(self.mode, Some(&xfdf), &dir);
                let output = service::avoid_overwriting(output, Path::new(&pdf));
                if let Err(message) = service::check_output_writable(&output) {
                    self.set_error(message, cx);
                    return;
                }
                service::convert(
                    self.mode,
                    Path::new(&xfdf),
                    &output,
                    Some(Path::new(&pdf)),
                    self.settings,
                )
            }
            ConversionMode::PdfToXfdf => {
                let pdf = Self::read_input(&self.pdf_path, cx);
                if pdf.trim().is_empty() {
                    self.set_error("请先选择 PDF 文件", cx);
                    return;
                }
                let output = service::output_file_path(self.mode, Some(&pdf), &dir);
                if let Err(message) = service::check_output_writable(&output) {
                    self.set_error(message, cx);
                    return;
                }
                service::convert(self.mode, Path::new(&pdf), &output, None, self.settings)
            }
        };

        match result {
            Ok(r) => {
                self.overview = r.overview;
                self.set_success(r.message, cx);
            }
            Err(e) => self.set_error(format!("转换失败：{e:#}"), cx),
        }
    }
}

// 路径所在的文件夹。没有上一级时是空串。
fn parent_dir(path: &Path) -> String {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(|parent| parent.display().to_string())
        .unwrap_or_default()
}
