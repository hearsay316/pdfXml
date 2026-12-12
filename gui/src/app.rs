use crate::service::{self, AnnotationOverview, ConversionMode};
use gpui_kit::component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputState},
    label::Label,
    scroll::ScrollableElement,
    tab::{Tab, TabBar},
    tag::Tag,
    ActiveTheme, Icon, IconName, Sizable, StyledExt, Theme, ThemeMode,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    div, px, App, AppContext, ClickEvent, Context, Entity, IntoElement, ParentElement,
    PathPromptOptions, Render, Styled, Window,
};
use pdfxml::LinkPageNumbering;
use std::path::{Path, PathBuf};

pub struct PdfXmlGuiApp {
    mode: ConversionMode,
    xfdf_path: Entity<InputState>,
    pdf_path: Entity<InputState>,
    output_dir: Entity<InputState>,
    settings: service::ConvertSettings,
    overview: AnnotationOverview,
    status_message: String,
    error_message: Option<String>,
}

impl PdfXmlGuiApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            mode: ConversionMode::XfdfToPdf,
            xfdf_path: cx.new(|cx| InputState::new(window, cx)),
            pdf_path: cx.new(|cx| InputState::new(window, cx)),
            output_dir: cx.new(|cx| InputState::new(window, cx)),
            settings: service::ConvertSettings::default(),
            overview: AnnotationOverview::default(),
            status_message: "准备就绪".to_string(),
            error_message: None,
        }
    }

    fn read_input(entity: &Entity<InputState>, cx: &App) -> String {
        entity.read(cx).value().to_string()
    }

    fn set_input_value(
        entity: &Entity<InputState>,
        value: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = value.into();
        entity.update(cx, |input, cx| input.set_value(value, window, cx));
    }

    fn set_error(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.error_message = Some(message.into());
        cx.notify();
    }

    fn set_success(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.error_message = None;
        self.status_message = message.into();
        cx.notify();
    }

    fn select_mode(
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

    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = if matches!(cx.theme().mode, ThemeMode::Dark) {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        Theme::change(next, Some(window), cx);
        cx.notify();
    }

    fn browse_xfdf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择 XFDF 文件".into()),
        });

        cx.spawn_in(window, async move |this, cx| {
            let paths = match receiver.await {
                Ok(Ok(Some(paths))) => paths,
                _ => return,
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };

            let _ = this.update_in(cx, |this, window, cx| {
                let s = path.display().to_string();
                let dir = path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                Self::set_input_value(&this.xfdf_path, s.clone(), window, cx);
                Self::set_input_value(&this.output_dir, dir, window, cx);
                this.set_success(format!("已选择 XFDF：{}", s), cx);
            });
        })
        .detach();
    }

    fn browse_pdf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择 PDF 文件".into()),
        });

        cx.spawn_in(window, async move |this, cx| {
            let paths = match receiver.await {
                Ok(Ok(Some(paths))) => paths,
                _ => return,
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };

            let _ = this.update_in(cx, |this, window, cx| {
                let s = path.display().to_string();
                let dir = path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                Self::set_input_value(&this.pdf_path, s.clone(), window, cx);
                Self::set_input_value(&this.output_dir, dir, window, cx);
                this.set_success(format!("已选择 PDF：{}", s), cx);
            });
        })
        .detach();
    }

    fn browse_output_dir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择输出文件夹".into()),
        });

        cx.spawn_in(window, async move |this, cx| {
            let paths = match receiver.await {
                Ok(Ok(Some(paths))) => paths,
                _ => return,
            };
            let Some(dir) = paths.into_iter().next() else {
                return;
            };

            let _ = this.update_in(cx, |this, window, cx| {
                let s = dir.display().to_string();
                Self::set_input_value(&this.output_dir, s.clone(), window, cx);
                this.set_success(format!("已选择输出文件夹：{}", s), cx);
            });
        })
        .detach();
    }

    /// Resolve the output file inside `dir`, deriving the file name from the input file.
    fn output_file_path(mode: ConversionMode, input: Option<&str>, dir: &str) -> PathBuf {
        let name = input
            .filter(|s| !s.trim().is_empty())
            .map(|s| service::suggest_output_path(Path::new(s), mode))
            .and_then(|p| p.file_name().map(|n| n.to_os_string()))
            .unwrap_or_else(|| {
                std::ffi::OsString::from(match mode {
                    ConversionMode::XfdfToPdf => "output.pdf",
                    ConversionMode::PdfToXfdf => "output.xfdf",
                })
            });
        Path::new(dir).join(name)
    }

    /// Windows refuses to overwrite a PDF that is open in a viewer. Probe the
    /// destination first so the user gets an actionable message instead of a
    /// bare "os error 5" from deep inside the exporter.
    fn check_output_writable(path: &Path) -> Result<(), String> {
        if !path.exists() {
            return Ok(());
        }
        match std::fs::OpenOptions::new().write(true).open(path) {
            Ok(_) => Ok(()),
            Err(e) => Err(format!(
                "输出文件不可写，可能正被 PDF 阅读器占用。请关闭该文件后重试：{}（{}）",
                path.display(),
                e
            )),
        }
    }

    /// Never write over the source PDF when the derived output name collides with it.
    fn avoid_overwriting(output: PathBuf, target: &Path) -> PathBuf {
        if output == target {
            let stem = output
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("output");
            let ext = output.extension().and_then(|s| s.to_str()).unwrap_or("pdf");
            output.with_file_name(format!("{stem}_annotated.{ext}"))
        } else {
            output
        }
    }

    fn load_annotations(&mut self, cx: &mut Context<Self>) {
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
                self.set_success(format!("已加载 {} 条批注", total), cx);
            }
            // `{:#}` prints the whole anyhow chain, not just the outer context.
            Err(e) => self.set_error(format!("加载失败：{e:#}"), cx),
        }
    }

    fn convert(&mut self, cx: &mut Context<Self>) {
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
                let output = Self::output_file_path(self.mode, Some(&xfdf), &dir);
                let output = Self::avoid_overwriting(output, Path::new(&pdf));
                if let Err(message) = Self::check_output_writable(&output) {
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
                let output = Self::output_file_path(self.mode, Some(&pdf), &dir);
                if let Err(message) = Self::check_output_writable(&output) {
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

    /// One labelled file picker row: caption on top, input plus browse button below.
    fn file_field(
        theme: &Theme,
        title: &'static str,
        icon: IconName,
        entity: &Entity<InputState>,
        browse_id: &'static str,
        action: fn(&mut Self, &mut Window, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .v_flex()
            .gap_2()
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Icon::new(icon)
                            .xsmall()
                            .text_color(theme.muted_foreground),
                    )
                    .child(
                        Label::new(title)
                            .text_xs()
                            .font_medium()
                            .text_color(theme.muted_foreground),
                    ),
            )
            .child(
                div()
                    .h_flex()
                    .gap_2()
                    .child(Input::new(entity).flex_1())
                    .child(
                        Button::new(browse_id)
                            .small()
                            .outline()
                            .icon(IconName::FolderOpen)
                            .tooltip("浏览文件")
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                action(this, window, cx)
                            })),
                    ),
            )
    }
}

impl Render for PdfXmlGuiApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let is_dark = matches!(theme.mode, ThemeMode::Dark);

        let is_error = self.error_message.is_some();
        let status_text = self
            .error_message
            .clone()
            .unwrap_or_else(|| self.status_message.clone());
        let (status_icon, status_color) = if is_error {
            (IconName::CircleAlert, theme.danger)
        } else {
            (IconName::CircleCheck, theme.success)
        };

        // ── Header ──────────────────────────────────────────────────────
        let header = div()
            .h(px(64.))
            .px_6()
            .flex_none()
            .h_flex()
            .items_center()
            .justify_between()
            .bg(theme.background)
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .size(px(36.))
                            .rounded_lg()
                            .bg(theme.primary)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                Icon::new(IconName::FileText)
                                    .small()
                                    .text_color(theme.primary_foreground),
                            ),
                    )
                    .child(
                        div()
                            .v_flex()
                            .gap_1()
                            .child(
                                Label::new("PDF 批注转换")
                                    .text_base()
                                    .font_semibold()
                                    .text_color(theme.foreground),
                            )
                            .child(
                                Label::new("XFDF 与 PDF 批注双向转换")
                                    .text_xs()
                                    .text_color(theme.muted_foreground),
                            ),
                    ),
            )
            .child(
                Button::new("theme-toggle")
                    .ghost()
                    .icon(if is_dark {
                        IconName::Sun
                    } else {
                        IconName::Moon
                    })
                    .tooltip(if is_dark {
                        "切换到浅色"
                    } else {
                        "切换到深色"
                    })
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_theme(window, cx))),
            );

        // ── Mode switch ─────────────────────────────────────────────────
        let mode_tabs = TabBar::new("mode-tabs")
            .segmented()
            .w_full()
            .selected_index(if self.mode == ConversionMode::XfdfToPdf {
                0
            } else {
                1
            })
            .child(
                Tab::new()
                    .label("XFDF → PDF")
                    .icon(IconName::FileText),
            )
            .child(Tab::new().label("PDF → XFDF").icon(IconName::File))
            .on_click(cx.listener(|this, ix: &usize, window, cx| {
                let mode = if *ix == 0 {
                    ConversionMode::XfdfToPdf
                } else {
                    ConversionMode::PdfToXfdf
                };
                this.select_mode(mode, window, cx);
            }));

        // ── File fields ─────────────────────────────────────────────────
        let mut fields = div().v_flex().gap_4();
        match self.mode {
            ConversionMode::XfdfToPdf => {
                fields = fields
                    .child(Self::file_field(
                        &theme,
                        "XFDF 文件",
                        IconName::FileText,
                        &self.xfdf_path,
                        "browse-xfdf",
                        Self::browse_xfdf,
                        cx,
                    ))
                    .child(Self::file_field(
                        &theme,
                        "目标 PDF",
                        IconName::File,
                        &self.pdf_path,
                        "browse-pdf",
                        Self::browse_pdf,
                        cx,
                    ));
            }
            ConversionMode::PdfToXfdf => {
                fields = fields.child(Self::file_field(
                    &theme,
                    "PDF 文件",
                    IconName::File,
                    &self.pdf_path,
                    "browse-pdf",
                    Self::browse_pdf,
                    cx,
                ));
            }
        }
        let resolved_output = {
            let dir = Self::read_input(&self.output_dir, cx);
            if dir.trim().is_empty() {
                None
            } else {
                let input = match self.mode {
                    ConversionMode::XfdfToPdf => Self::read_input(&self.xfdf_path, cx),
                    ConversionMode::PdfToXfdf => Self::read_input(&self.pdf_path, cx),
                };
                Some(Self::output_file_path(self.mode, Some(&input), &dir))
            }
        };

        fields = fields
            .child(Self::file_field(
                &theme,
                "输出文件夹",
                IconName::FolderOpen,
                &self.output_dir,
                "browse-output-dir",
                Self::browse_output_dir,
                cx,
            ))
            .child(
                Label::new(match &resolved_output {
                    Some(path) => format!("将输出：{}", path.display()),
                    None => "文件名将根据输入文件自动生成".to_string(),
                })
                .text_xs()
                .text_color(theme.muted_foreground),
            );

        // ── Options for XFDF → PDF ─────────────────────────────────────
        // 页内链接的页码基数只影响读进来的 XFDF，PDF → XFDF 方向用不上，所以只在这个方向显示。
        let zero_based_link_pages = (self.mode == ConversionMode::XfdfToPdf).then(|| {
            Checkbox::new("zero-based-link-pages")
                .label("页内链接的页码从 0 起算（兼容 0.1.x）")
                .tooltip("默认从 1 起算，和 WebViewer 一致。0.1.x 版写出的 XFDF 请勾选，否则链接会跳到下一页。")
                .checked(self.settings.link_page_numbering == LinkPageNumbering::ZeroBased)
                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.settings.link_page_numbering = if *checked {
                        LinkPageNumbering::ZeroBased
                    } else {
                        LinkPageNumbering::OneBased
                    };
                    cx.notify();
                }))
        });

        // ── Settings card ───────────────────────────────────────────────
        let settings_card = div()
            .v_flex()
            .gap_5()
            .p_5()
            .rounded_lg()
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .child(
                div()
                    .v_flex()
                    .gap_1()
                    .child(
                        Label::new("转换设置")
                            .text_base()
                            .font_semibold()
                            .text_color(theme.foreground),
                    )
                    .child(
                        Label::new("选择转换方向与文件，然后开始转换")
                            .text_xs()
                            .text_color(theme.muted_foreground),
                    ),
            )
            .child(mode_tabs)
            .child(fields)
            .children(zero_based_link_pages)
            .child(
                div()
                    .h_flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("load")
                            .outline()
                            .icon(IconName::Eye)
                            .label("预览批注")
                            .on_click(cx.listener(|this, _, _, cx| this.load_annotations(cx))),
                    )
                    .child(
                        Button::new("convert")
                            .primary()
                            .icon(IconName::Play)
                            .label("开始转换")
                            .on_click(cx.listener(|this, _, _, cx| this.convert(cx))),
                    ),
            );

        // ── Status callout ──────────────────────────────────────────────
        let status = div()
            .h_flex()
            .items_start()
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(status_color.opacity(0.08))
            .border_1()
            .border_color(status_color.opacity(0.25))
            .child(
                Icon::new(status_icon)
                    .xsmall()
                    .text_color(status_color),
            )
            .child(
                Label::new(status_text)
                    .text_sm()
                    .text_color(status_color)
                    .flex_1()
                    .min_w(px(0.)),
            );

        let left_column = div()
            .v_flex()
            .gap_4()
            .flex_1()
            .min_w(px(0.))
            .child(settings_card)
            .child(status);

        // ── Preview column ──────────────────────────────────────────────
        let mut preview_header_right = div().h_flex().items_center().gap_2();
        if self.overview.total_annotations > 0 {
            preview_header_right = preview_header_right.child(
                Tag::secondary()
                    .small()
                    .rounded_full()
                    .child(format!("{} 条", self.overview.total_annotations)),
            );
        }

        let mut preview_body = div()
            .v_flex()
            .gap_2()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scrollbar();

        if self.overview.rows.is_empty() {
            preview_body = preview_body.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .py_10()
                    .child(
                        Icon::new(IconName::Inbox)
                            .large()
                            .text_color(theme.muted_foreground),
                    )
                    .child(
                        Label::new("暂无批注数据")
                            .text_sm()
                            .font_medium()
                            .text_color(theme.foreground),
                    )
                    .child(
                        Label::new("选择文件后点击「预览批注」")
                            .text_xs()
                            .text_color(theme.muted_foreground),
                    ),
            );
        } else {
            for row in self.overview.rows.iter() {
                preview_body = preview_body.child(
                    div()
                        .p_3()
                        .rounded_md()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.background)
                        .v_flex()
                        .gap_2()
                        .child(
                            div()
                                .h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    Tag::secondary()
                                        .small()
                                        .rounded_full()
                                        .child(row.annotation_type.clone()),
                                )
                                .child(
                                    Label::new(format!("第 {} 页", row.page))
                                        .text_xs()
                                        .text_color(theme.muted_foreground),
                                )
                                .child(div().flex_1())
                                .child(
                                    Label::new(format!("#{}", row.index))
                                        .text_xs()
                                        .text_color(theme.muted_foreground),
                                ),
                        )
                        .when(!row.contents.is_empty(), |this| {
                            this.child(
                                Label::new(row.contents.clone())
                                    .text_sm()
                                    .text_color(theme.foreground),
                            )
                        }),
                );
            }
        }

        let mut preview_extra = div().v_flex().gap_4();
        if !self.overview.type_counts.is_empty() {
            let mut chips = div().h_flex().flex_wrap().gap_1();
            for (type_name, count) in &self.overview.type_counts {
                chips = chips.child(
                    Tag::secondary()
                        .small()
                        .rounded_full()
                        .child(format!("{} · {}", type_name, count)),
                );
            }
            preview_extra = preview_extra.child(chips);
        }

        let preview_card = div()
            .h_full()
            .w(px(380.))
            .flex_none()
            .v_flex()
            .gap_4()
            .p_5()
            .rounded_lg()
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .v_flex()
                            .gap_1()
                            .child(
                                Label::new("批注概览")
                                    .text_base()
                                    .font_semibold()
                                    .text_color(theme.foreground),
                            )
                            .child(
                                Label::new("转换或预览后显示详情")
                                    .text_xs()
                                    .text_color(theme.muted_foreground),
                            ),
                    )
                    .child(preview_header_right),
            )
            .child(
                div()
                    .h_flex()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .rounded_md()
                            .bg(theme.muted)
                            .p_3()
                            .v_flex()
                            .gap_1()
                            .child(
                                Label::new(self.overview.total_annotations.to_string())
                                    .text_2xl()
                                    .font_bold()
                                    .text_color(theme.foreground),
                            )
                            .child(
                                Label::new("批注总数")
                                    .text_xs()
                                    .text_color(theme.muted_foreground),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .rounded_md()
                            .bg(theme.muted)
                            .p_3()
                            .v_flex()
                            .gap_1()
                            .child(
                                Label::new(self.overview.total_pages.to_string())
                                    .text_2xl()
                                    .font_bold()
                                    .text_color(theme.foreground),
                            )
                            .child(
                                Label::new("页数")
                                    .text_xs()
                                    .text_color(theme.muted_foreground),
                            ),
                    ),
            )
            .child(preview_extra)
            .child(preview_body);

        // ── Body ────────────────────────────────────────────────────────
        let body = div().flex_1().min_h(px(0.)).bg(theme.muted).child(
            div()
                .h_flex()
                .items_stretch()
                .gap_5()
                .size_full()
                .max_w(px(1200.))
                .mx_auto()
                .p_5()
                .child(left_column)
                .child(preview_card),
        );

        div()
            .size_full()
            .v_flex()
            .bg(theme.background)
            .child(header)
            .child(div().h(px(1.)).flex_none().bg(theme.border))
            .child(body)
    }
}
