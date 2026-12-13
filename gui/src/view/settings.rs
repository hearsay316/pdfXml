//! “转换设置”卡片：方向、要选的文件、页码基数的选项，和两个按钮。

use crate::service::{self, ConversionMode};
use crate::state::PdfXmlGuiApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::label::Label;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{IconName, StyledExt, Theme};
use gpui_kit::{div, Context, IntoElement, ParentElement, Styled};
use pdfxml::LinkPageNumbering;

pub(super) fn card(
    app: &PdfXmlGuiApp,
    theme: &Theme,
    cx: &mut Context<PdfXmlGuiApp>,
) -> impl IntoElement {
    // 方向
    let mode_tabs = TabBar::new("mode-tabs")
        .segmented()
        .w_full()
        .selected_index(if app.mode == ConversionMode::XfdfToPdf {
            0
        } else {
            1
        })
        .child(Tab::new().label("XFDF → PDF").icon(IconName::FileText))
        .child(Tab::new().label("PDF → XFDF").icon(IconName::File))
        .on_click(cx.listener(|this, ix: &usize, window, cx| {
            let mode = if *ix == 0 {
                ConversionMode::XfdfToPdf
            } else {
                ConversionMode::PdfToXfdf
            };
            this.select_mode(mode, window, cx);
        }));

    // 文件。XFDF → PDF 方向要选两个文件，另一个方向只要一个。
    let mut fields = div().v_flex().gap_4();
    match app.mode {
        ConversionMode::XfdfToPdf => {
            fields = fields
                .child(super::file_field(
                    theme,
                    "XFDF 文件",
                    IconName::FileText,
                    &app.xfdf_path,
                    "browse-xfdf",
                    PdfXmlGuiApp::browse_xfdf,
                    cx,
                ))
                .child(super::file_field(
                    theme,
                    "目标 PDF",
                    IconName::File,
                    &app.pdf_path,
                    "browse-pdf",
                    PdfXmlGuiApp::browse_pdf,
                    cx,
                ));
        }
        ConversionMode::PdfToXfdf => {
            fields = fields.child(super::file_field(
                theme,
                "PDF 文件",
                IconName::File,
                &app.pdf_path,
                "browse-pdf",
                PdfXmlGuiApp::browse_pdf,
                cx,
            ));
        }
    }
    // 选好了输出文件夹时，把将要生成的文件名显示出来。
    let resolved_output = {
        let dir = PdfXmlGuiApp::read_input(&app.output_dir, cx);
        if dir.trim().is_empty() {
            None
        } else {
            let input = match app.mode {
                ConversionMode::XfdfToPdf => PdfXmlGuiApp::read_input(&app.xfdf_path, cx),
                ConversionMode::PdfToXfdf => PdfXmlGuiApp::read_input(&app.pdf_path, cx),
            };
            Some(service::output_file_path(app.mode, Some(&input), &dir))
        }
    };

    fields = fields
        .child(super::file_field(
            theme,
            "输出文件夹",
            IconName::FolderOpen,
            &app.output_dir,
            "browse-output-dir",
            PdfXmlGuiApp::browse_output_dir,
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

    // 页内链接的页码基数只影响读进来的 XFDF，PDF → XFDF 方向用不上，所以只在这个方向显示。
    let zero_based_link_pages = (app.mode == ConversionMode::XfdfToPdf).then(|| {
        Checkbox::new("zero-based-link-pages")
            .label("页内链接的页码从 0 起算（兼容 0.1.x）")
            .tooltip("默认从 1 起算，和 WebViewer 一致。0.1.x 版写出的 XFDF 请勾选，否则链接会跳到下一页。")
            .checked(app.settings.link_page_numbering == LinkPageNumbering::ZeroBased)
            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                this.settings.link_page_numbering = if *checked {
                    LinkPageNumbering::ZeroBased
                } else {
                    LinkPageNumbering::OneBased
                };
                cx.notify();
            }))
    });

    div()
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
                        .label("预览注释")
                        .on_click(cx.listener(|this, _, _, cx| this.load_annotations(cx))),
                )
                .child(
                    Button::new("convert")
                        .primary()
                        .icon(IconName::Play)
                        .label("开始转换")
                        .on_click(cx.listener(|this, _, _, cx| this.convert(cx))),
                ),
        )
}
