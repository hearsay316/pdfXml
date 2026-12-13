//! 按类型把 PDF 里的注释字典转成模型。`annotation_from_pdf_dict` 是总入口。

use super::*;

impl PdfAnnotationExporter {
    // 读一页的 `/Annots`。单条注释读不了只记进 `skipped`，不让整页失败；
    // `/Annots` 数组本身有问题、或者里面引用了取不到的对象时才返回错误。
    pub(in crate::pdf) fn read_annotations_from_page(
        document: &lopdf::Document,
        page_id: lopdf::ObjectId,
        page_index: usize,
        skipped: &mut Vec<SkippedAnnotation>,
    ) -> Result<Vec<Annotation>> {
        let page_obj = document.get_object(page_id)?;
        let page_dict = page_obj
            .as_dict()
            .map_err(|e| PdfXmlError::PdfProcessing(format!("无效页面对象: {}", e)))?;

        let annots = match page_dict.get(b"Annots") {
            Ok(obj) => Self::resolve_object(document, obj)?
                .as_array()
                .map_err(|e| PdfXmlError::PdfProcessing(format!("Annots 不是数组: {}", e)))?,
            Err(_) => return Ok(Vec::new()),
        };

        let mut annotations = Vec::new();
        for annot_obj in annots {
            let resolved = Self::resolve_object(document, annot_obj)?;
            let annot_dict = resolved
                .as_dict()
                .map_err(|e| PdfXmlError::PdfProcessing(format!("注释对象不是字典: {}", e)))?;

            match Self::annotation_from_pdf_dict(document, annot_dict, page_index) {
                Ok(Some(annotation)) => annotations.push(annotation),
                Ok(None) => {
                    let subtype = annot_dict
                        .get(b"Subtype")
                        .ok()
                        .and_then(|s| s.as_name().ok())
                        .map(|n| String::from_utf8_lossy(n).to_string())
                        .unwrap_or_else(|| "未知".into());
                    let message = format!("不支持的注释类型: {}", subtype);
                    warn!("跳过第 {} 页的一条注释: {}", page_index + 1, message);
                    skipped.push(SkippedAnnotation {
                        page: page_index,
                        subtype,
                        name: Self::dict_string(document, annot_dict, b"NM").unwrap_or(None),
                        reason: message,
                    });
                }
                Err(err) => {
                    let subtype = annot_dict
                        .get(b"Subtype")
                        .ok()
                        .and_then(|s| s.as_name().ok())
                        .map(|n| String::from_utf8_lossy(n).to_string())
                        .unwrap_or_else(|| "未知".into());
                    warn!("跳过第 {} 页的一条注释: {}", page_index + 1, err);
                    skipped.push(SkippedAnnotation {
                        page: page_index,
                        subtype,
                        name: None,
                        reason: err.to_string(),
                    });
                }
            }
        }

        Ok(annotations)
    }

    // 把一条 PDF 注释字典转成 [`Annotation`]，按 `/Subtype` 分派。
    //
    // 返回 `Ok(None)` 表示类型不支持（没有 `/Subtype` 的对象也算），返回错误表示字段有问题，
    // 这条注释读不了。两种情况都会被调用方记进 skipped。
    pub(in crate::pdf) fn annotation_from_pdf_dict(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        page: usize,
    ) -> Result<Option<Annotation>> {
        let subtype = match dict.get(b"Subtype") {
            Ok(obj) => Self::object_name(Self::resolve_object(document, obj)?)
                .ok_or_else(|| PdfXmlError::PdfProcessing("注释 Subtype 不是名称".to_string()))?,
            Err(_) => return Ok(None),
        };

        let (border_style, dashes) = if matches!(
            subtype.as_str(),
            "FreeText" | "Square" | "Circle" | "Line" | "Polygon" | "PolyLine" | "Ink" | "Link"
        ) {
            Self::read_border_fields(document, dict)?
        } else {
            (None, None)
        };
        let mut base = AnnotationBase {
            name: Self::dict_string(document, dict, b"NM")?,
            page,
            rect: Self::dict_rect(document, dict, b"Rect")?,
            title: Self::dict_string(document, dict, b"T")?,
            subject: Self::dict_string(document, dict, b"Subj")?,
            contents: Self::dict_string(document, dict, b"Contents")?,
            creation_date: Self::dict_string(document, dict, b"CreationDate")?,
            modification_date: Self::dict_string(document, dict, b"M")?,
            color: Self::dict_color(document, dict, b"C")?,
            opacity: Self::dict_number(document, dict, b"CA")?.unwrap_or(1.0) as f32,
            flags: Self::dict_integer(document, dict, b"F")?.unwrap_or(0) as u32,
            intent: Self::dict_name_or_string(document, dict, b"IT")?,
            border_style,
            dashes,
            extra: Self::dict_string(document, dict, b"RC")?
                .map(|rich| HashMap::from([("contents-richtext".into(), rich)]))
                .unwrap_or_default(),
        };
        Self::read_review_fields(document, dict, &mut base.extra)?;

        let annotation = match subtype.as_str() {
            "Text" => Some(Annotation::Text(TextAnnotation {
                base,
                open: Self::dict_bool(document, dict, b"Open")?.unwrap_or(false),
                icon_type: Self::dict_name_or_string(document, dict, b"Name")?
                    .unwrap_or_else(|| "Note".to_string()),
            })),
            "Highlight" => Some(Annotation::Highlight(HighlightAnnotation {
                base,
                coords: Self::dict_number_list(document, dict, b"QuadPoints")?
                    .map(Self::numbers_to_csv),
            })),
            "Underline" => Some(Annotation::Underline(UnderlineAnnotation {
                base,
                coords: Self::dict_number_list(document, dict, b"QuadPoints")?
                    .map(Self::numbers_to_csv),
            })),
            "StrikeOut" => Some(Annotation::StrikeOut(StrikeOutAnnotation {
                base,
                coords: Self::dict_number_list(document, dict, b"QuadPoints")?
                    .map(Self::numbers_to_csv),
            })),
            "Squiggly" => Some(Annotation::Squiggly(SquigglyAnnotation {
                base,
                coords: Self::dict_number_list(document, dict, b"QuadPoints")?
                    .map(Self::numbers_to_csv),
            })),
            "FreeText" => {
                let default_style = Self::dict_string(document, dict, b"DS")?;
                let default_appearance = Self::dict_string(document, dict, b"DA")?;
                // 文字颜色：WebViewer 写的 /TextColor → 默认样式串里的 color → 默认外观串，和 WebViewer 读 PDF 的顺序一致。
                // 不取注释主色 /C：在 FreeText 上它是填充色（背景），不是文字色。三级都取不到时为空，
                // 写 PDF 按黑色、写 XFDF 不带 TextColor。写入那一侧见 `build_freetext_render_spec`。
                let text_color = Self::dict_color(document, dict, b"TextColor")?
                    .or_else(|| parse_color_from_style(default_style.as_deref()))
                    .or_else(|| {
                        default_appearance
                            .as_deref()
                            .and_then(parse_text_color_from_da_hex)
                    });
                let mut base = base;
                base.extra.insert("_width-explicit".into(), "1".into());
                Some(Annotation::FreeText(FreeTextAnnotation {
                    base,
                    default_style,
                    default_appearance,
                    text_color,
                    align: Self::dict_integer(document, dict, b"Q")?.unwrap_or(0) as i32,
                    callout: Self::dict_number_list(document, dict, b"CL")?
                        .map(|values| {
                            CalloutLine::from_coordinates(&values).ok_or_else(|| {
                                PdfXmlError::PdfProcessing("无效 PDF FreeText CL".into())
                            })
                        })
                        .transpose()?,
                    fringe: Self::dict_rect(document, dict, b"RD")?,
                    head_style: Self::dict_name_or_string(document, dict, b"LE")?
                        .map(|name| {
                            LineEndingStyle::from_name(&name).ok_or_else(|| {
                                PdfXmlError::PdfProcessing(format!("无效 PDF FreeText LE: {name}"))
                            })
                        })
                        .transpose()?
                        .unwrap_or_default(),
                    width: Self::annotation_width(document, dict)?.unwrap_or(1.0),
                }))
            }
            "Square" => Some(Annotation::Square(SquareAnnotation {
                base,
                width: Self::annotation_width(document, dict)?.unwrap_or(1.0),
                interior_color: Self::dict_color(document, dict, b"IC")?,
            })),
            "Circle" => Some(Annotation::Circle(CircleAnnotation {
                base,
                width: Self::annotation_width(document, dict)?.unwrap_or(1.0),
                interior_color: Self::dict_color(document, dict, b"IC")?,
            })),
            "Line" => {
                let line = Self::dict_number_list(document, dict, b"L")?;
                let (start, end) = if let Some(values) = line {
                    if values.len() >= 4 {
                        // 和别的坐标一样按统一的写法输出，见 `numbers_to_pairs`。
                        (
                            Some(Self::numbers_to_pairs(&values[..2], " ")),
                            Some(Self::numbers_to_pairs(&values[2..4], " ")),
                        )
                    } else {
                        (None, None)
                    }
                } else {
                    (None, None)
                };
                let (head_style, tail_style) = Self::line_ending_styles(document, dict)?;
                Some(Annotation::Line(LineAnnotation {
                    base,
                    start,
                    end,
                    head_style,
                    tail_style,
                    width: Self::annotation_width(document, dict)?.unwrap_or(1.0),
                    interior_color: Self::dict_color(document, dict, b"IC")?,
                }))
            }
            "Polygon" => Some(Annotation::Polygon(Self::polygon_from_pdf(
                document, dict, base, true,
            )?)),
            "PolyLine" => Some(Annotation::Polygon(Self::polygon_from_pdf(
                document, dict, base, false,
            )?)),
            "Ink" => Some(Annotation::Ink(InkAnnotation {
                base,
                ink_list: Self::dict_ink_list(document, dict, b"InkList")?.unwrap_or_default(),
                width: Self::annotation_width(document, dict)?.unwrap_or(1.0),
            })),
            "Stamp" => Some(Annotation::Stamp(StampAnnotation {
                base,
                icon: Self::dict_name_or_string(document, dict, b"Name")?.unwrap_or_default(),
                image_data: Self::stamp_image_data_from_annotation(document, dict)?,
            })),
            "Link" => Some(Annotation::Link(Self::read_link(document, dict, base)?)),
            "Caret" => Some(Annotation::Caret(CaretAnnotation {
                base,
                symbol: match Self::dict_name_or_string(document, dict, b"Sy")?
                    .as_deref()
                    .unwrap_or("None")
                {
                    "None" => CaretSymbol::None,
                    "P" => CaretSymbol::P,
                    other => {
                        return Err(PdfXmlError::PdfProcessing(format!(
                            "无效 Caret symbol: {other}"
                        )))
                    }
                },
                fringe: Self::dict_rect(document, dict, b"RD")?,
            })),
            "Popup" => Some(Annotation::Popup(PopupAnnotation {
                base,
                open: Self::dict_bool(document, dict, b"Open")?.unwrap_or(false),
                parent_name: Self::popup_parent_name(document, dict)?,
            })),
            other => {
                warn!("跳过不支持的注释类型: {}", other);
                None
            }
        };

        Ok(annotation)
    }

    pub(in crate::pdf) fn polygon_from_pdf(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        base: AnnotationBase,
        is_closed: bool,
    ) -> Result<PolygonAnnotation> {
        // PDF 里折线没有单独的端点字段，端点样式和直线一样放在 /LE（起点、终点）。
        let (head_style, tail_style) = if is_closed {
            (String::new(), String::new())
        } else {
            Self::line_ending_styles(document, dict)?
        };
        Ok(PolygonAnnotation {
            base,
            vertices: Self::dict_number_list(document, dict, b"Vertices")?
                .map(Self::numbers_to_vertices),
            is_closed,
            width: Self::annotation_width(document, dict)?.unwrap_or(1.0),
            interior_color: Self::dict_color(document, dict, b"IC")?,
            head_style: LineEndingStyle::from_name(&head_style).unwrap_or_default(),
            tail_style: LineEndingStyle::from_name(&tail_style).unwrap_or_default(),
        })
    }
}
