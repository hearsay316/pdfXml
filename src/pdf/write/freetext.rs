//! 把一条自由文本写成 PDF 的注释字典。自由文本是属性最多的一种注释：文字、文字色、底色、
//! 边框、对齐、引出线、内边距、富文本，每一项在 PDF 里都有对应的地方。

use super::*;

impl PdfAnnotationExporter {
    pub(in crate::pdf) fn build_freetext_render_spec(
        annotation: &FreeTextAnnotation,
    ) -> Option<FreeTextRenderSpec> {
        // 把 FreeText 画出来需要的信息先整理好：文字内容、带文字色的默认外观串、对齐方式、是不是中日韩文字。
        // 后面生成西文外观流和中文外观流时都只看这份说明。
        let base = &annotation.base;
        let contents = base.contents.as_ref()?.trim().to_string();
        if contents.is_empty() {
            return None;
        }

        // 文字色先看 TextColor，再看 defaultstyle 里的 color:。不看注释主色 `/C`：
        // FreeText 上它是填充色（背景），不是文字色；而且 Acrobat 常把 `/DA` 写成白色、真正的文字色放在 defaultstyle 里。
        let style_color = parse_color_from_style(annotation.default_style.as_deref());
        let preferred_text_color = annotation.text_color.as_deref().or(style_color.as_deref());
        let align = if annotation.align != 0 {
            annotation.align
        } else {
            parse_alignment_from_style(annotation.default_style.as_deref())
        };
        let is_cjk = contains_chinese(&contents);

        // 这里的 da 只给外观流画文字用：文字色已经放进去了。
        // 写进注释字典的 `/DA` 不带文字色，见 `build_freetext_annotation`。
        Some(FreeTextRenderSpec {
            contents,
            da: apply_text_color_to_da(
                &Self::freetext_base_da(annotation, is_cjk),
                preferred_text_color,
            ),
            align,
            is_cjk,
            background: Self::freetext_background(annotation),
        })
    }

    /// 写进 PDF `/DA` 的字符串：输入的默认外观串原样保留（包括颜色算子），只有中日韩文字才换字体。
    pub(in crate::pdf) fn freetext_base_da(
        annotation: &FreeTextAnnotation,
        is_cjk: bool,
    ) -> String {
        let default_appearance = annotation
            .default_appearance
            .as_deref()
            .filter(|da| !da.trim().is_empty());
        // 中日韩文字必须引用一个阅读器重新生成外观时也找得到的字体。页面资源里的 `/F0` 不行：
        // 它带的是 GBK 编码，表示不了写进 `/Contents` 的 UTF-16 文本。所以用标准的不嵌入字体 STSong-Light。
        match default_appearance {
            Some(da) if is_cjk => replace_font_in_da(da, "/STSong-Light"),
            Some(da) => da.trim().to_string(),
            None if is_cjk => "/STSong-Light 12 Tf".to_string(),
            None => "/Helvetica 12 Tf".to_string(),
        }
    }

    /// FreeText 写进 PDF 的 `/DS`，以及是否还需要 `/TextColor`（WebViewer 自己的扩展键）。
    ///
    /// WebViewer 读 PDF 时的文字色是 `/TextColor` → `/DS` 的 `color:` → `/DA` 的 `rg` → 黑色，
    /// 和它读 XFDF 时的优先级一致（`TextColor` 属性压过默认样式），也就是模型里 `text_color` 的优先级。
    ///
    /// `/DA` 里的 `rg` 是边框色，不能再借它传文字色，所以：
    /// - 默认样式里没有文字色、按上面的顺序回退也得不到它时，补进 `/DS`（Acrobat 也认 `color:`）；
    /// - 默认样式里有、但和 `text_color` 不一致时，只能用 `/TextColor` 压过去。
    pub(in crate::pdf) fn build_freetext_ds(
        annotation: &FreeTextAnnotation,
        da: &str,
    ) -> (Option<String>, Option<Color>) {
        let style = annotation.default_style.as_deref();
        let style_color = parse_color_from_style(style).and_then(|hex| Color::from_hex(&hex));
        let Some(text_color) = annotation.text_color.as_deref().and_then(Color::from_hex) else {
            return (annotation.default_style.clone(), None);
        };
        if let Some(style_color) = style_color {
            let conflicts =
                !color_close((style_color.r, style_color.g, style_color.b), &text_color);
            return (
                annotation.default_style.clone(),
                conflicts.then_some(text_color),
            );
        }
        let fallback = border_color_from_da(da).unwrap_or((0.0, 0.0, 0.0));
        if color_close(fallback, &text_color) {
            return (annotation.default_style.clone(), None);
        }
        let property = format!("color: {};", color_hex(&text_color));
        let style = match style {
            Some(existing) if !existing.trim().is_empty() => {
                let existing = existing.trim_end().trim_end_matches(';').trim_end();
                format!("{existing}; {property}")
            }
            _ => property,
        };
        (Some(style), None)
    }

    /// FreeText 最终写进 PDF 的 `/DA`，以及外观里边框和引出线用的颜色（`None` 表示不画）。
    ///
    /// 边框色只认默认外观串里的第一个 `rg`，没有就不画边框。WebViewer 没有边框色时也不画
    /// （只有同时给了填充色 `color` 时它把填充色当边框色，和底色同色，看不出来）。
    /// 引出线例外：没有边框色的引出线看不见，所以按文字色 → 填充色 → 黑色取一个，
    /// 并写进 `/DA`，让 WebViewer 读到的边框色和外观流里画的一致。
    pub(in crate::pdf) fn freetext_border(
        annotation: &FreeTextAnnotation,
        base_da: &str,
        spec: Option<&FreeTextRenderSpec>,
    ) -> (String, Option<(f32, f32, f32)>) {
        if let Some(rgb) = border_color_from_da(base_da) {
            return (base_da.to_string(), Some(rgb));
        }
        if annotation.callout.is_none() {
            return (base_da.to_string(), None);
        }
        let rgb = spec
            .map(|s| extract_fill_color_from_da(&s.da))
            .or_else(|| Self::freetext_background(annotation))
            .unwrap_or((0.0, 0.0, 0.0));
        (
            format!("{} {} {} rg {}", rgb.0, rgb.1, rgb.2, base_da),
            Some(rgb),
        )
    }

    /// FreeText 的背景色，也就是 XFDF 的 `color`（PDF 的 `/C`）。
    /// WebViewer 导入 XFDF 时把它铺满文本框，再在上面画边框和文字。
    pub(in crate::pdf) fn freetext_background(
        annotation: &FreeTextAnnotation,
    ) -> Option<(f32, f32, f32)> {
        annotation
            .base
            .color
            .as_deref()
            .and_then(Color::from_hex)
            .map(|c| (c.r, c.g, c.b))
    }

    /// FreeText 的默认资源 `/DR`。`/DA` 里写到的字体要能在这里找到，阅读器才会用它来重新生成外观
    ///（找不到就去页面资源里找，再找不到就用自己的默认字体）。
    ///
    /// 中日韩文字配一个 STSong-Light 的 Type0 字体，编码是 UniGB-UCS2-H，能表示 UTF-16 写的 `/Contents`；
    /// 其他文字按标准 14 款字体声明，不嵌入字体文件。
    pub(in crate::pdf) fn build_freetext_dr(da: &str, is_cjk: bool) -> lopdf::Dictionary {
        let resource_name =
            parse_font_resource_name_from_da(da).unwrap_or_else(|| "Helvetica".to_string());
        let mut fonts = lopdf::Dictionary::new();

        if is_cjk {
            let mut descriptor = lopdf::Dictionary::new();
            descriptor.set("Type", lopdf::Object::Name(b"FontDescriptor".to_vec()));
            descriptor.set("FontName", lopdf::Object::Name(b"STSong-Light".to_vec()));
            descriptor.set("Flags", lopdf::Object::Integer(6));
            descriptor.set(
                "FontBBox",
                lopdf::Object::Array(vec![
                    lopdf::Object::Integer(-25),
                    lopdf::Object::Integer(-254),
                    lopdf::Object::Integer(1000),
                    lopdf::Object::Integer(880),
                ]),
            );
            descriptor.set("ItalicAngle", number(0.0));
            descriptor.set("Ascent", lopdf::Object::Integer(880));
            descriptor.set("Descent", lopdf::Object::Integer(-120));
            descriptor.set("CapHeight", lopdf::Object::Integer(880));
            descriptor.set("StemV", lopdf::Object::Integer(93));

            let mut cid_font = lopdf::Dictionary::new();
            cid_font.set("Type", lopdf::Object::Name(b"Font".to_vec()));
            cid_font.set("Subtype", lopdf::Object::Name(b"CIDFontType0".to_vec()));
            cid_font.set("BaseFont", lopdf::Object::Name(b"STSong-Light".to_vec()));
            cid_font.set(
                "CIDSystemInfo",
                lopdf::Object::Dictionary({
                    let mut info = lopdf::Dictionary::new();
                    info.set(
                        "Registry",
                        lopdf::Object::String(b"Adobe".to_vec(), lopdf::StringFormat::Literal),
                    );
                    info.set(
                        "Ordering",
                        lopdf::Object::String(b"GB1".to_vec(), lopdf::StringFormat::Literal),
                    );
                    info.set("Supplement", lopdf::Object::Integer(4));
                    info
                }),
            );
            cid_font.set("FontDescriptor", lopdf::Object::Dictionary(descriptor));

            let mut type0 = lopdf::Dictionary::new();
            type0.set("Type", lopdf::Object::Name(b"Font".to_vec()));
            type0.set("Subtype", lopdf::Object::Name(b"Type0".to_vec()));
            type0.set("BaseFont", lopdf::Object::Name(b"STSong-Light".to_vec()));
            type0.set("Encoding", lopdf::Object::Name(b"UniGB-UCS2-H".to_vec()));
            type0.set(
                "DescendantFonts",
                lopdf::Object::Array(vec![lopdf::Object::Dictionary(cid_font)]),
            );

            fonts.set(resource_name.as_bytes(), lopdf::Object::Dictionary(type0));
        } else {
            let mut font = lopdf::Dictionary::new();
            font.set("Type", lopdf::Object::Name(b"Font".to_vec()));
            font.set("Subtype", lopdf::Object::Name(b"Type1".to_vec()));
            font.set(
                "BaseFont",
                lopdf::Object::Name(normalize_base_font_name(&resource_name).into_bytes()),
            );
            fonts.set(resource_name.as_bytes(), lopdf::Object::Dictionary(font));
        }

        let mut dr = lopdf::Dictionary::new();
        dr.set("Font", lopdf::Object::Dictionary(fonts));
        dr
    }

    /// 生成富文本片段（`<span>`）用的 CSS：字体、字号、颜色。
    ///
    /// 有的阅读器（比如 WPS）从 `/RC` 里读 FreeText 的编辑内容，片段没写字号就会把这一段弄丢，
    /// 编辑器里显示字号 0.0、什么都画不出来。所以字号一定要写出来：
    /// 先看 `defaultstyle`，再看默认外观串，都没有时是 12。
    pub(in crate::pdf) fn build_freetext_rich_text_style(
        annotation: &FreeTextAnnotation,
    ) -> String {
        let mut style = String::new();

        if let Some(ds) = annotation.default_style.as_deref() {
            for segment in ds.split(';') {
                if let Some((property, value)) = segment.split_once(':') {
                    if property.trim().eq_ignore_ascii_case("font") {
                        let value = value.trim();
                        let mut parts = value.split_whitespace();
                        if let Some(family) = parts.next() {
                            style.push_str(&format!("font-family:{};", family));
                        }
                        if let Some(size) = parts.next() {
                            let size = size.trim_end_matches("pt");
                            if size.parse::<f32>().is_ok() {
                                style.push_str(&format!("font-size:{}pt;", size));
                            }
                        }
                    }
                }
            }
        }

        if !style.contains("font-size:") {
            let size = annotation
                .default_appearance
                .as_deref()
                .map(parse_font_size_from_da)
                .unwrap_or(12.0);
            style.push_str(&format!("font-size:{}pt;", size));
        }
        if !style.contains("font-family:") {
            if let Some(name) = annotation
                .default_appearance
                .as_deref()
                .and_then(parse_font_resource_name_from_da)
            {
                style.push_str(&format!("font-family:{};", name));
            }
        }

        let color = parse_color_from_style(annotation.default_style.as_deref())
            .or_else(|| annotation.text_color.clone())
            .and_then(|hex| Color::from_hex(&hex))
            .or_else(|| {
                annotation.default_appearance.as_deref().map(|da| {
                    let (r, g, b) = extract_fill_color_from_da(da);
                    Color { r, g, b }
                })
            });
        if let Some(color) = color {
            style.push_str(&format!(
                "color:#{:02X}{:02X}{:02X};",
                (color.r.clamp(0.0, 1.0) * 255.0).round() as u8,
                (color.g.clamp(0.0, 1.0) * 255.0).round() as u8,
                (color.b.clamp(0.0, 1.0) * 255.0).round() as u8
            ));
        }

        style
    }

    /// FreeText 的 `/RC`（富文本内容）。阅读器自己重新生成外观、或者用户双击进入编辑时会读它。
    ///
    /// 没有 `/RC` 时，Acrobat 等阅读器只用 `/Contents` 加 `/DA` 重画，字体对不上时文字会变成空白
    ///（点一下注释，文字就消失了）。`/RC` 给出一份带样式的 Unicode 文本，Acrobat 自己写 FreeText 时也会带这个字段。
    ///
    /// XFDF 里带了富文本（`contents-richtext`）就原样使用；否则用纯文本正文生成，每行一个 `<p>`。
    /// 没有正文也没有富文本时返回 `None`。
    pub(in crate::pdf) fn build_freetext_rich_text(
        annotation: &FreeTextAnnotation,
    ) -> Option<String> {
        if let Some(rich) = annotation.base.extra.get("contents-richtext") {
            return Some(rich.clone());
        }
        let contents = annotation.base.contents.as_deref()?.trim();
        if contents.is_empty() {
            return None;
        }

        let escape = |value: &str| {
            value
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        };

        let style = Self::build_freetext_rich_text_style(annotation);
        let span_open = if style.is_empty() {
            "<span>".to_string()
        } else {
            format!("<span style=\"{}\">", style)
        };

        let mut body = String::from(
            "<body xfa:APIVersion=\"Acrobat:10.1.3\" xfa:spec=\"2.0.2\" \
             xmlns=\"http://www.w3.org/1999/xhtml\" \
             xmlns:xfa=\"http://www.xfa.org/schema/xfa-data/1.0/\">",
        );
        for line in contents.lines() {
            body.push_str("<p>");
            body.push_str(&span_open);
            body.push_str(&escape(line));
            body.push_str("</span></p>");
        }
        body.push_str("</body>");
        Some(body)
    }

    /// 组装 FreeText 的 PDF 字典，顺序是：公共字段 → 背景色 → `/DS` 与 `/TextColor`（文字色）→
    /// `/RC`（富文本）→ `/DA`、`/DR` 与边框色 → 引出线、内边距 → 外观流。边框字段（`/BS`）由调用方随后写入。
    pub(in crate::pdf) fn build_freetext_annotation(
        &self,
        document: &mut lopdf::Document,
        annotation: &FreeTextAnnotation,
    ) -> Result<lopdf::Dictionary> {
        let mut dict = Self::build_base_annotation_dict(&Annotation::FreeText(annotation.clone()));
        // FreeText 的 `/C` 是文本框的背景色。公共字段在没写颜色时会补一个黄色，那是给便签用的默认值，
        // 留在这里会把白字注释变成一个空黄的框。所以 XFDF 没写颜色时把 `/C` 去掉。
        if annotation.base.color.is_none() {
            dict.remove(b"C");
        }

        let spec = Self::build_freetext_render_spec(annotation);
        let is_cjk = spec.as_ref().map(|s| s.is_cjk).unwrap_or(false);
        // WebViewer 读 PDF 时把 `/DA` 的 `rg` 当作边框色（见 `border_color_from_da`），文字色另走
        // `/DS` 的 `color:`。以前把文字色写进 `/DA`，所有自由文本的边框都跟着变成了文字色。
        let base_da = Self::freetext_base_da(annotation, is_cjk);
        let (default_style, text_color_key) = Self::build_freetext_ds(annotation, &base_da);
        if let Some(style) = default_style {
            dict.set(
                "DS",
                lopdf::Object::String(style.into_bytes(), lopdf::StringFormat::Literal),
            );
        }
        if let Some(color) = text_color_key {
            dict.set("TextColor", lopdf::Object::Array(color.to_pdf_array()));
        }

        // 多数标注工具写出的注释默认可打印。不带打印位（4）的话，严格按标志位行事的阅读器会跳过它。
        let flags = annotation.base.flags | 4;
        dict.set("F", lopdf::Object::Integer(flags as i64));

        // 源 XFDF 自带富文本时用它（公共字段已经写进了 `/RC`）；没带时才用纯文本正文生成一份。
        if !annotation.base.extra.contains_key("contents-richtext") {
            if let Some(rich) = Self::build_freetext_rich_text(annotation) {
                dict.set("RC", pdf_text_string(&rich));
            }
        }

        let (da, stroke) = Self::freetext_border(annotation, &base_da, spec.as_ref());
        dict.set("DA", pdf_text_string(&da));
        // `/DA` 里的字体名先在注释自己的 `/DR` 里找。不写 `/DR` 的话，
        // 不退回页面资源里找的阅读器（比如 WPS）打开编辑器时字体会不认识、字号是 0。
        dict.set(
            "DR",
            lopdf::Object::Dictionary(Self::build_freetext_dr(&da, is_cjk)),
        );
        dict.set(
            "Q",
            lopdf::Object::Integer(
                spec.as_ref().map(|s| s.align).unwrap_or(annotation.align) as i64
            ),
        );
        if let Some(fringe) = &annotation.fringe {
            dict.set("RD", lopdf::Object::Array(fringe.to_pdf_array()));
        }
        if let Some(callout) = &annotation.callout {
            dict.set(
                "CL",
                lopdf::Object::Array(callout.coordinates().iter().map(|v| number(*v)).collect()),
            );
            if annotation.base.intent.is_none() {
                dict.set("IT", lopdf::Object::Name(b"FreeTextCallout".to_vec()));
            }
        }
        if annotation.callout.is_some() || annotation.head_style != LineEndingStyle::None {
            dict.set(
                "LE",
                lopdf::Object::Name(annotation.head_style.name().as_bytes().to_vec()),
            );
        }
        // 边框只在线宽大于 0、并且有边框色时才画（和 WebViewer 的判断一致）；
        // 其余没有引出线、内边距和透明度的自由文本只画底色（写了颜色时）和文字。
        let border = annotation.width > 0.0 && stroke.is_some();
        let background = Self::freetext_background(annotation);
        let ap_stream = if annotation.callout.is_some()
            || annotation.fringe.is_some()
            || border
            || annotation.base.opacity != 1.0
        {
            // 内边距把矩形占满时画不出文字区域：只影响这一条注释，降级为不写外观并告警，
            // 注释本身的属性照常写入。字体等真正生成外观失败的错误照常上报，不悄悄吞掉。
            if !Self::freetext_has_text_area(annotation) {
                warn!(
                    "第 {} 页的一条 FreeText 未生成外观流: 内边距未留下有效文字区域",
                    annotation.base.page + 1
                );
                None
            } else {
                Self::build_freetext_appearance(
                    document,
                    &mut dict,
                    annotation,
                    spec.as_ref(),
                    stroke,
                    background,
                )?
            }
        } else if let Some(spec) = spec {
            Some(if spec.is_cjk {
                Self::build_cjk_ap_stream(&spec, annotation.base.rect.as_ref())?
            } else {
                Self::build_text_ap_stream(&spec, annotation.base.rect.as_ref())
            })
        } else {
            // 正文为空但写了颜色：仍然是一块有底色的框。
            background.map(|background| {
                Self::build_background_ap_stream(annotation.base.rect.as_ref(), background)
            })
        };
        let Some(ap_stream) = ap_stream else {
            return Ok(dict);
        };
        let ap_stream_id = document.add_object(ap_stream);
        dict.set(
            "AP",
            lopdf::Object::Dictionary({
                let mut ap_dict = lopdf::Dictionary::new();
                ap_dict.set("N", lopdf::Object::Reference(ap_stream_id));
                ap_dict
            }),
        );

        Ok(dict)
    }
}

impl PdfAnnotationExporter {
    /// FreeText 外观的范围：规范化后的矩形，和扣掉内边距之后的文字区域。
    pub(in crate::pdf) fn freetext_text_area(annotation: &FreeTextAnnotation) -> (Rect, Rect) {
        let rect = annotation.base.rect.clone().unwrap_or(Rect {
            left: 100.0,
            bottom: 700.0,
            right: 200.0,
            top: 720.0,
        });
        let bounds = Rect {
            left: rect.left.min(rect.right),
            bottom: rect.bottom.min(rect.top),
            right: rect.left.max(rect.right),
            top: rect.bottom.max(rect.top),
        };
        let (left, bottom, right, top) = annotation
            .fringe
            .as_ref()
            .map(|r| (r.left, r.bottom, r.right, r.top))
            .unwrap_or_default();
        let text_rect = Rect {
            left: bounds.left + left,
            bottom: bounds.bottom + bottom,
            right: bounds.right - right,
            top: bounds.top - top,
        };
        (bounds, text_rect)
    }

    /// 内边距不比矩形大，还留着能放文字的区域。
    pub(in crate::pdf) fn freetext_has_text_area(annotation: &FreeTextAnnotation) -> bool {
        let (_, text_rect) = Self::freetext_text_area(annotation);
        text_rect.right > text_rect.left && text_rect.top > text_rect.bottom
    }

    /// `stroke` 是边框和引出线的颜色，由 `freetext_border` 决定；`None` 表示没有边框色。
    /// `background` 是铺满文本框的底色（XFDF 的 `color`）；`None` 表示没有底色。
    pub(in crate::pdf) fn build_freetext_appearance(
        document: &mut lopdf::Document,
        dict: &mut lopdf::Dictionary,
        annotation: &FreeTextAnnotation,
        spec: Option<&FreeTextRenderSpec>,
        stroke: Option<(f32, f32, f32)>,
        background: Option<(f32, f32, f32)>,
    ) -> Result<Option<lopdf::Object>> {
        let (bounds, text_rect) = Self::freetext_text_area(annotation);
        if text_rect.right <= text_rect.left || text_rect.top <= text_rect.bottom {
            return Err(processing("FreeText fringe 未留下有效文字区域"));
        }
        let mut outer = bounds;
        if let Some(callout) = &annotation.callout {
            let margin = if annotation.head_style == LineEndingStyle::None {
                annotation.width as f64 / 2.0
            } else {
                (annotation.width as f64 * 4.0).max(6.0) + annotation.width as f64
            };
            for point in callout.coordinates().as_chunks::<2>().0 {
                outer.left = outer.left.min(point[0] - margin);
                outer.bottom = outer.bottom.min(point[1] - margin);
                outer.right = outer.right.max(point[0] + margin);
                outer.top = outer.top.max(point[1] + margin);
            }
        }
        let width = (outer.right - outer.left) as f32;
        let height = (outer.top - outer.bottom) as f32;
        if !width.is_finite()
            || !height.is_finite()
            || [outer.left, outer.bottom, outer.right, outer.top]
                .iter()
                .any(|n| !(*n as f32).is_finite())
        {
            return Err(processing("FreeText 外观范围超出 PDF 数值范围"));
        }
        dict.set("Rect", lopdf::Object::Array(outer.to_pdf_array()));
        dict.set(
            "RD",
            lopdf::Object::Array(
                Rect {
                    left: text_rect.left - outer.left,
                    bottom: text_rect.bottom - outer.bottom,
                    right: outer.right - text_rect.right,
                    top: outer.top - text_rect.top,
                }
                .to_pdf_array(),
            ),
        );
        let x = (text_rect.left - outer.left) as f32;
        let y = (text_rect.bottom - outer.bottom) as f32;
        let text_width = (text_rect.right - text_rect.left) as f32;
        let text_height = (text_rect.top - text_rect.bottom) as f32;
        let mut content = String::from("q\n/Opacity gs\n");
        if let Some((r, g, b)) = background {
            // 底色铺满整个文本框，内边距也在里面；边框、引出线和文字都画在它上面。
            let (left, bottom, right, top) = annotation
                .fringe
                .as_ref()
                .map(|fringe| (fringe.left, fringe.bottom, fringe.right, fringe.top))
                .unwrap_or_default();
            content.push_str(&format!(
                "{r} {g} {b} rg\n{} {} {} {} re\nf\n",
                x - left as f32,
                y - bottom as f32,
                text_width + (left + right) as f32,
                text_height + (bottom + top) as f32,
            ));
        }
        if let Some((r, g, b)) = stroke {
            content.push_str(&format!(
                "{r} {g} {b} RG\n{r} {g} {b} rg\n{} w\n{}",
                annotation.width,
                Self::border_dash_commands(&annotation.base)
            ));
            if annotation.width > 0.0 {
                if let Some(callout) = &annotation.callout {
                    let coords = callout.coordinates();
                    for (index, point) in coords.as_chunks::<2>().0.iter().enumerate() {
                        content.push_str(&format!(
                            "{} {} {}\n",
                            point[0] - outer.left,
                            point[1] - outer.bottom,
                            if index == 0 { "m" } else { "l" }
                        ));
                    }
                    content.push_str("S\n[] 0 d\n");
                    if let Some(path) = Self::build_arrowhead_path(
                        (coords[0] - outer.left) as f32,
                        (coords[1] - outer.bottom) as f32,
                        (coords[2] - outer.left) as f32,
                        (coords[3] - outer.bottom) as f32,
                        annotation.width * 4.0,
                        annotation.head_style.name(),
                    ) {
                        content.push_str(&path);
                    }
                    content.push_str(&Self::border_dash_commands(&annotation.base));
                }
                let inset = annotation.width / 2.0;
                content.push_str(&format!(
                    "{} {} {} {} re\nS\n",
                    x + inset,
                    y + inset,
                    (text_width - annotation.width).max(0.0),
                    (text_height - annotation.width).max(0.0)
                ));
            }
        }
        let mut resources = lopdf::Dictionary::new();
        let mut opacity = lopdf::Dictionary::new();
        opacity.set("Type", lopdf::Object::Name(b"ExtGState".to_vec()));
        opacity.set("CA", number(annotation.base.opacity));
        opacity.set("ca", number(annotation.base.opacity));
        let mut states = lopdf::Dictionary::new();
        states.set("Opacity", opacity);
        resources.set("ExtGState", states);
        let padding = annotation.width;
        let inner_width = text_width - padding * 2.0;
        let inner_height = text_height - padding * 2.0;
        if let Some(spec) = spec.filter(|_| inner_width > 0.0 && inner_height > 0.0) {
            let local_rect = Rect {
                left: 0.0,
                bottom: 0.0,
                right: inner_width as f64,
                top: inner_height as f64,
            };
            // 底色已经在外层流里铺过，文字这一层不再铺：两层都铺的话，半透明时内层会叠深。
            let text_spec = FreeTextRenderSpec {
                background: None,
                ..spec.clone()
            };
            let text = if text_spec.is_cjk {
                Self::build_cjk_ap_stream(&text_spec, Some(&local_rect))?
            } else {
                Self::build_text_ap_stream(&text_spec, Some(&local_rect))
            };
            let mut xobjects = lopdf::Dictionary::new();
            xobjects.set("Text", lopdf::Object::Reference(document.add_object(text)));
            resources.set("XObject", xobjects);
            content.push_str(&format!(
                "q\n{} {} {} {} re\nW n\n1 0 0 1 {} {} cm\n/Text Do\nQ\n",
                x + padding,
                y + padding,
                inner_width,
                inner_height,
                x + padding,
                y + padding
            ));
        }
        content.push_str("Q\n");
        let mut stream = lopdf::Dictionary::new();
        stream.set("Type", lopdf::Object::Name(b"XObject".to_vec()));
        stream.set("Subtype", lopdf::Object::Name(b"Form".to_vec()));
        stream.set("FormType", 1);
        stream.set(
            "BBox",
            lopdf::Object::Array(vec![
                number(0.0),
                number(0.0),
                number(width),
                number(height),
            ]),
        );
        stream.set("Resources", resources);
        Ok(Some(lopdf::Object::Stream(lopdf::Stream::new(
            stream,
            content.into_bytes(),
        ))))
    }
}
