//! 页面和页面树：新建一页、把页面挂到页面树上、把注释挂到页面上。

use super::*;

impl PdfAnnotationExporter {
    // PDF 不是简单地把页面放进一个列表里。
    // 它会用一棵“页面树”来管理所有页面。
    // 如果要往现有 PDF 里补新页，就得先找到这棵树的根。
    pub(in crate::pdf) fn pages_root_id(document: &lopdf::Document) -> Result<lopdf::ObjectId> {
        let root_id = match document.trailer.get(b"Root") {
            Ok(lopdf::Object::Reference(id)) => *id,
            Ok(_) => {
                return Err(PdfXmlError::PdfProcessing(
                    "PDF Catalog Root 不是间接对象".to_string(),
                ));
            }
            Err(e) => {
                return Err(PdfXmlError::PdfProcessing(format!(
                    "无法读取 PDF Catalog Root: {}",
                    e
                )));
            }
        };

        let catalog = document
            .get_object(root_id)?
            .as_dict()
            .map_err(|e| PdfXmlError::PdfProcessing(format!("PDF Catalog 不是字典: {}", e)))?;

        match catalog.get(b"Pages") {
            Ok(lopdf::Object::Reference(id)) => Ok(*id),
            Ok(_) => Err(PdfXmlError::PdfProcessing(
                "PDF Pages 根节点不是间接对象".to_string(),
            )),
            Err(e) => Err(PdfXmlError::PdfProcessing(format!(
                "无法读取 PDF Pages 根节点: {}",
                e
            ))),
        }
    }

    // 现有 PDF 补页时，需要把新页挂回原文档的 Pages 树。
    // 补新页时，除了创建页面对象，还要把它登记进 Pages 树。
    // 这里负责做三件事：
    // 1. 让新页的 Parent 指向 Pages 根
    // 2. 把新页加进 Kids 列表
    // 3. 把总页数 Count 加 1
    pub(in crate::pdf) fn attach_page_to_pages_root(
        document: &mut lopdf::Document,
        pages_root_id: lopdf::ObjectId,
        page_id: lopdf::ObjectId,
    ) -> Result<()> {
        if let Some(lopdf::Object::Dictionary(dict)) = document.objects.get_mut(&page_id) {
            dict.set("Parent", lopdf::Object::Reference(pages_root_id));
        } else {
            return Err(PdfXmlError::PdfProcessing(
                "新增页面对象不是字典".to_string(),
            ));
        }

        if let Some(lopdf::Object::Dictionary(dict)) = document.objects.get_mut(&pages_root_id) {
            let mut kids = match dict.get(b"Kids") {
                Ok(obj) => obj
                    .as_array()
                    .map_err(|e| PdfXmlError::PdfProcessing(format!("Pages/Kids 不是数组: {}", e)))?
                    .clone(),
                Err(_) => Vec::new(),
            };
            kids.push(lopdf::Object::Reference(page_id));

            let count = dict
                .get(b"Count")
                .ok()
                .and_then(Self::object_number)
                .unwrap_or(0.0) as i64;

            dict.set("Kids", lopdf::Object::Array(kids));
            dict.set("Count", lopdf::Object::Integer(count + 1));
            Ok(())
        } else {
            Err(PdfXmlError::PdfProcessing(
                "PDF Pages 根节点不是字典".to_string(),
            ))
        }
    }

    // 这个函数负责“真正新建一页”。
    // 它会同时准备：
    // 1. 页面本身
    // 2. 页面里要挂的注释
    // 3. 让这页至少有一段能被阅读器识别的内容流
    pub(in crate::pdf) fn create_page(
        &mut self,
        document: &mut lopdf::Document,
        _font_name: &str,
        font_id: lopdf::ObjectId,
        annotations: &[&Annotation],
        page_number: usize,
    ) -> Result<lopdf::ObjectId> {
        // 空白页也放一段最简单的内容流，保证页面在各个阅读器里都能被识别。
        let content_stream = format!(
            "BT\n/F1 12 Tf\n50 {} Td\n(Annotations - Page {}) Tj\nET\n",
            self.page_size.1 as i32 - 50,
            page_number + 1
        );

        let content_id = document.add_object(lopdf::Stream::new(
            lopdf::Dictionary::new(),
            content_stream.as_bytes().to_vec(),
        ));

        let annot_ids = self.create_annotation_objects(document, annotations)?;
        let annots_array = lopdf::Object::Array(
            annot_ids
                .iter()
                .map(|id| lopdf::Object::Reference(*id))
                .collect::<Vec<_>>(),
        );

        let mut page_dict = lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"Page".to_vec())),
            ("Parent", lopdf::Object::Null),
            (
                "MediaBox",
                lopdf::Object::Array(vec![
                    number(0.0),
                    number(0.0),
                    number(self.page_size.0),
                    number(self.page_size.1),
                ]),
            ),
            ("Contents", lopdf::Object::Reference(content_id)),
            (
                "Resources",
                lopdf::Object::Dictionary({
                    let mut r = lopdf::Dictionary::new();
                    r.set(
                        "Font",
                        lopdf::Dictionary::from_iter(vec![(
                            "F1",
                            lopdf::Object::Reference(font_id),
                        )]),
                    );
                    r
                }),
            ),
        ]);

        if !annot_ids.is_empty() {
            page_dict.set("Annots", annots_array);
        }

        let page_id = document.add_object(page_dict);
        // 新建页面时顺手回填 P，保持注释和页面的双向关联完整。
        // 前面创建注释时，还不知道最终页面对象的编号。
        // 现在 page_id 已经有了，就回过头把每条注释的 `P` 字段补上，
        // 告诉 PDF：“这条注释属于这一页”。
        for annot_id in &annot_ids {
            if let Some(lopdf::Object::Dictionary(dict)) = document.objects.get_mut(annot_id) {
                dict.set("P", lopdf::Object::Reference(page_id));
            }
        }

        Ok(page_id)
    }

    pub(in crate::pdf) fn add_annotations_to_page(
        &mut self,
        document: &mut lopdf::Document,
        page_id: lopdf::ObjectId,
        annotations: &[&Annotation],
        _font_id: lopdf::ObjectId,
    ) -> Result<()> {
        let new_ids = self.create_annotation_objects(document, annotations)?;
        let new_refs: Vec<lopdf::Object> = new_ids
            .iter()
            .map(|id| lopdf::Object::Reference(*id))
            .collect();

        for annot_id in &new_ids {
            if let Some(lopdf::Object::Dictionary(dict)) =
                document.objects.get_mut(&(annot_id.0, annot_id.1))
            {
                dict.set("P", lopdf::Object::Reference(page_id));
            }
        }

        let (existing_annots, indirect_annots) = {
            let page_dict = document
                .get_object(page_id)?
                .as_dict()
                .map_err(|e| PdfXmlError::PdfProcessing(format!("无效页面对象: {}", e)))?;
            let annots = page_dict.get(b"Annots").ok();
            (
                annots.and_then(|o| o.as_array().ok().cloned()),
                annots.and_then(|o| o.as_reference().ok()),
            )
        };

        // /Annots 可以是页面里的直接数组，也可以是指向间接对象的引用（很多阅读器保存时这样写）。
        // 间接引用时必须在原数组上追加；换成新的直接数组会把原有注释全部丢掉。
        if let Some(annots_id) = indirect_annots {
            if let Some(lopdf::Object::Array(existing)) = document.objects.get_mut(&annots_id) {
                existing.extend(new_refs.iter().cloned());
                return Ok(());
            }
        }

        let new_annots = if let Some(mut arr) = existing_annots {
            arr.extend(new_refs);
            arr
        } else {
            new_refs
        };

        if let Some(lopdf::Object::Dictionary(dict)) =
            document.objects.get_mut(&(page_id.0, page_id.1))
        {
            dict.set("Annots", lopdf::Object::Array(new_annots));
        }

        Ok(())
    }

    // 给新建的页面搭文档结构：`/Pages` 节点挂上所有页面，`/Catalog` 指向它，再写进 trailer 的 `/Root`。
    pub(in crate::pdf) fn setup_document_structure(
        &self,
        document: &mut lopdf::Document,
        page_ids: &[lopdf::ObjectId],
    ) -> Result<()> {
        let kids: Vec<lopdf::Object> = page_ids
            .iter()
            .map(|id| lopdf::Object::Reference(*id))
            .collect();
        let pg_dict = lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"Pages".to_vec())),
            ("Kids", lopdf::Object::Array(kids)),
            ("Count", lopdf::Object::Integer(page_ids.len() as i64)),
        ]);
        let pg_id = document.add_object(pg_dict);

        for id in page_ids {
            if let Some(lopdf::Object::Dictionary(dict)) = document.objects.get_mut(&(id.0, id.1)) {
                dict.set("Parent", lopdf::Object::Reference(pg_id));
            }
        }

        let catalog_id = document.add_object(lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"Catalog".to_vec())),
            ("Pages", lopdf::Object::Reference(pg_id)),
        ]));
        document
            .trailer
            .set("Root", lopdf::Object::Reference(catalog_id));
        Ok(())
    }

    // 这一层负责把“内存里的注释结构体”变成“PDF 里的对象”。
    // 先全部创建出来，再补 Popup 这种需要互相引用的关系。
    fn create_annotation_objects(
        &mut self,
        document: &mut lopdf::Document,
        annotations: &[&Annotation],
    ) -> Result<Vec<lopdf::ObjectId>> {
        let mut ids = Vec::new();
        // 先记住“注释名字 -> 注释对象编号”。
        // 这样后面处理 Popup 时，才能按名字找到它真正对应的父注释对象。
        let mut named_annotations = HashMap::new();
        let mut popup_links = Vec::new();

        for annotation in annotations {
            let annot_dict = self.build_annotation(document, annotation)?;
            let annot_id = document.add_object(annot_dict);
            // 页内链接的目标先记下来，等页面树建完再把页引用填进 Dest（见 resolve_pending_link_destinations）。
            if let Annotation::Link(LinkAnnotation {
                target: Some(LinkTarget::Page { page, .. }),
                ..
            }) = annotation
            {
                self.pending_link_destinations.push((annot_id, *page));
            }

            if let Some(name) = annotation.base().name.as_ref() {
                match named_annotations.entry(name.clone()) {
                    Entry::Vacant(entry) => {
                        entry.insert(annot_id);
                    }
                    Entry::Occupied(_) => {
                        warn!("同一页上出现重复注释名称 {:?}，Popup 关联可能不稳定", name);
                    }
                }
            }

            if let Annotation::Popup(popup) = annotation {
                if let Some(parent_name) = popup.parent_name.as_ref() {
                    popup_links.push((annot_id, parent_name.clone()));
                }
            }

            ids.push(annot_id);
        }

        // Popup 需要靠名字回连到父注释，读回 XFDF 时才能恢复 parent。
        // Popup 不是只保存一个父名字就够了，
        // 在 PDF 里它真正需要的是“指向父注释对象”的引用。
        // 所以这里第二轮再把这些对象引用补上。
        for (popup_id, parent_name) in popup_links {
            if let Some(parent_id) = named_annotations.get(&parent_name).copied() {
                if let Some(lopdf::Object::Dictionary(dict)) = document.objects.get_mut(&popup_id) {
                    dict.set("Parent", lopdf::Object::Reference(parent_id));
                }
                if let Some(lopdf::Object::Dictionary(dict)) = document.objects.get_mut(&parent_id)
                {
                    dict.set("Popup", lopdf::Object::Reference(popup_id));
                }
            } else {
                warn!("未找到 Popup 父注释 {:?}，跳过 Parent 关联", parent_name);
            }
        }

        Ok(ids)
    }
}
