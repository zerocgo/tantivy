#[allow(clippy::needless_pass_by_value)]
#[scarf::bridge]
pub mod tantivy {
    use std::collections::HashSet;
    use std::fs;
    use std::sync::Mutex;

    use ::tantivy::collector::TopDocs;
    use ::tantivy::directory::MmapDirectory;
    use ::tantivy::query::QueryParser;
    use ::tantivy::schema::{
        FieldType as TantivyFieldType, IndexRecordOption, NumericOptions, Schema as TantivySchema,
        TantivyDocument, TextFieldIndexing, TextOptions, Value as TantivyValue,
    };
    use ::tantivy::{
        Index as TantivyIndex, IndexReader, IndexWriter as TantivyIndexWriter, ReloadPolicy, Term,
    };

    #[scarf(export)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum FieldType {
        Text,
        String,
        U64,
        I64,
        F64,
    }

    #[scarf(export)]
    #[derive(Clone, Debug, PartialEq)]
    pub enum Value {
        Text(String),
        U64(u64),
        I64(i64),
        F64(f64),
    }

    #[scarf(record)]
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct FieldSpec {
        pub name: String,
        pub field_type: FieldType,
        pub stored: bool,
        pub indexed: bool,
        pub fast: bool,
    }

    #[scarf(record)]
    #[derive(Clone, Debug, PartialEq)]
    pub struct FieldEntry {
        pub field: String,
        pub value: Value,
    }

    #[scarf(record)]
    #[derive(Clone, Debug, PartialEq)]
    pub struct SearchHit {
        pub score: f32,
        pub doc_id: u32,
        pub fields: Vec<FieldEntry>,
    }

    #[scarf(export)]
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum TantivyError {
        Schema(String),
        Index(String),
        Query(String),
        InvalidField(String),
        WriterClosed,
    }

    #[scarf(object)]
    pub struct Schema {
        inner: TantivySchema,
    }

    #[scarf(object)]
    pub struct Index {
        inner: TantivyIndex,
        reader: IndexReader,
    }

    #[scarf(object)]
    pub struct IndexWriter {
        inner: Mutex<Option<TantivyIndexWriter>>,
        schema: TantivySchema,
    }

    fn build_reader(index: &TantivyIndex) -> Result<IndexReader, TantivyError> {
        index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()
            .map_err(|e| TantivyError::Index(e.to_string()))
    }

    impl Schema {
        #[scarf(export)]
        pub fn build(fields: Vec<FieldSpec>) -> Result<Self, TantivyError> {
            if fields.is_empty() {
                return Err(TantivyError::Schema(
                    "schema must define at least one field".to_string(),
                ));
            }

            let mut seen = HashSet::with_capacity(fields.len());
            let mut builder = TantivySchema::builder();

            for spec in fields {
                if spec.name.is_empty() {
                    return Err(TantivyError::Schema(
                        "field name must not be empty".to_string(),
                    ));
                }
                if !seen.insert(spec.name.clone()) {
                    return Err(TantivyError::Schema(format!(
                        "duplicate field name: {}",
                        spec.name
                    )));
                }

                match spec.field_type {
                    FieldType::Text => {
                        let mut opts = TextOptions::default();
                        if spec.indexed {
                            opts = opts.set_indexing_options(
                                TextFieldIndexing::default()
                                    .set_tokenizer("default")
                                    .set_index_option(IndexRecordOption::WithFreqsAndPositions),
                            );
                        }
                        if spec.stored {
                            opts = opts.set_stored();
                        }
                        if spec.fast {
                            opts = opts.set_fast("raw");
                        }
                        builder.add_text_field(&spec.name, opts);
                    }
                    FieldType::String => {
                        let mut opts = TextOptions::default();
                        if spec.indexed {
                            opts = opts.set_indexing_options(
                                TextFieldIndexing::default()
                                    .set_tokenizer("raw")
                                    .set_index_option(IndexRecordOption::Basic),
                            );
                        }
                        if spec.stored {
                            opts = opts.set_stored();
                        }
                        if spec.fast {
                            opts = opts.set_fast("raw");
                        }
                        builder.add_text_field(&spec.name, opts);
                    }
                    FieldType::U64 => {
                        let opts = numeric_options(spec.stored, spec.indexed, spec.fast);
                        builder.add_u64_field(&spec.name, opts);
                    }
                    FieldType::I64 => {
                        let opts = numeric_options(spec.stored, spec.indexed, spec.fast);
                        builder.add_i64_field(&spec.name, opts);
                    }
                    FieldType::F64 => {
                        let opts = numeric_options(spec.stored, spec.indexed, spec.fast);
                        builder.add_f64_field(&spec.name, opts);
                    }
                }
            }

            Ok(Self {
                inner: builder.build(),
            })
        }
    }

    fn numeric_options(stored: bool, indexed: bool, fast: bool) -> NumericOptions {
        let mut opts = NumericOptions::default();
        if indexed {
            opts = opts.set_indexed();
        }
        if stored {
            opts = opts.set_stored();
        }
        if fast {
            opts = opts.set_fast();
        }
        opts
    }

    impl Index {
        #[scarf(export)]
        pub fn open_in_ram(schema: &Schema) -> Result<Self, TantivyError> {
            let inner = TantivyIndex::create_in_ram(schema.inner.clone());
            let reader = build_reader(&inner)?;
            Ok(Self { inner, reader })
        }

        #[scarf(export)]
        pub fn open_or_create(path: &str, schema: &Schema) -> Result<Self, TantivyError> {
            fs::create_dir_all(path).map_err(|e| TantivyError::Index(e.to_string()))?;
            let dir = MmapDirectory::open(path).map_err(|e| TantivyError::Index(e.to_string()))?;
            let inner = TantivyIndex::open_or_create(dir, schema.inner.clone())
                .map_err(|e| TantivyError::Index(e.to_string()))?;
            let reader = build_reader(&inner)?;
            Ok(Self { inner, reader })
        }

        #[scarf(export)]
        pub fn open_existing(path: &str) -> Result<Self, TantivyError> {
            let inner =
                TantivyIndex::open_in_dir(path).map_err(|e| TantivyError::Index(e.to_string()))?;
            let reader = build_reader(&inner)?;
            Ok(Self { inner, reader })
        }

        #[scarf(export)]
        pub fn writer(&self, memory_budget_bytes: usize) -> Result<IndexWriter, TantivyError> {
            let writer = self
                .inner
                .writer(memory_budget_bytes)
                .map_err(|e| TantivyError::Index(e.to_string()))?;
            Ok(IndexWriter {
                inner: Mutex::new(Some(writer)),
                schema: self.inner.schema(),
            })
        }

        #[scarf(export)]
        pub fn reload(&self) -> Result<(), TantivyError> {
            self.reader
                .reload()
                .map_err(|e| TantivyError::Index(e.to_string()))
        }

        #[scarf(export)]
        pub fn num_docs(&self) -> u64 {
            self.reader.searcher().num_docs()
        }

        #[scarf(export)]
        pub fn search(
            &self,
            query: &str,
            default_fields: Vec<String>,
            limit: usize,
        ) -> Result<Vec<SearchHit>, TantivyError> {
            let schema = self.inner.schema();
            let mut fields = Vec::with_capacity(default_fields.len());
            for name in default_fields {
                let field = schema
                    .get_field(&name)
                    .map_err(|_| TantivyError::InvalidField(name))?;
                fields.push(field);
            }

            let parser = QueryParser::for_index(&self.inner, fields);
            let parsed = parser
                .parse_query(query)
                .map_err(|e| TantivyError::Query(e.to_string()))?;

            if limit == 0 {
                return Ok(Vec::new());
            }

            let searcher = self.reader.searcher();
            let top_docs = searcher
                .search(&parsed, &TopDocs::with_limit(limit).order_by_score())
                .map_err(|e| TantivyError::Query(e.to_string()))?;

            let mut hits = Vec::with_capacity(top_docs.len());
            for (score, doc_address) in top_docs {
                let doc: TantivyDocument = searcher
                    .doc(doc_address)
                    .map_err(|e| TantivyError::Index(e.to_string()))?;
                let mut entries = Vec::new();
                for (field, val) in doc.field_values() {
                    let name = schema.get_field_name(field).to_string();
                    let converted = if let Some(s) = val.as_str() {
                        Some(Value::Text(s.to_string()))
                    } else if let Some(v) = val.as_u64() {
                        Some(Value::U64(v))
                    } else if let Some(v) = val.as_i64() {
                        Some(Value::I64(v))
                    } else {
                        val.as_f64().map(Value::F64)
                    };
                    if let Some(value) = converted {
                        entries.push(FieldEntry { field: name, value });
                    }
                }
                hits.push(SearchHit {
                    score,
                    doc_id: doc_address.doc_id,
                    fields: entries,
                });
            }

            Ok(hits)
        }
    }

    impl IndexWriter {
        fn with_writer<T>(
            &self,
            f: impl FnOnce(&mut TantivyIndexWriter) -> Result<T, TantivyError>,
        ) -> Result<T, TantivyError> {
            let mut guard = self.inner.lock().map_err(|_| TantivyError::WriterClosed)?;
            let Some(writer) = guard.as_mut() else {
                return Err(TantivyError::WriterClosed);
            };
            f(writer)
        }

        #[scarf(export)]
        pub fn add_document(&self, fields: Vec<FieldEntry>) -> Result<u64, TantivyError> {
            let mut doc = TantivyDocument::new();
            for entry in fields {
                let field = self
                    .schema
                    .get_field(&entry.field)
                    .map_err(|_| TantivyError::InvalidField(entry.field.clone()))?;
                let field_type = self.schema.get_field_entry(field).field_type();
                match (field_type, entry.value) {
                    (TantivyFieldType::Str(_), Value::Text(s)) => doc.add_text(field, s),
                    (TantivyFieldType::U64(_), Value::U64(v)) => doc.add_u64(field, v),
                    (TantivyFieldType::I64(_), Value::I64(v)) => doc.add_i64(field, v),
                    (TantivyFieldType::F64(_), Value::F64(v)) => doc.add_f64(field, v),
                    _ => {
                        return Err(TantivyError::InvalidField(format!(
                            "value type mismatch for field {}",
                            entry.field
                        )));
                    }
                }
            }

            self.with_writer(|writer| {
                writer
                    .add_document(doc)
                    .map_err(|e| TantivyError::Index(e.to_string()))
            })
        }

        #[scarf(export)]
        pub fn delete_term_text(&self, field: &str, value: &str) -> Result<u64, TantivyError> {
            let f = self
                .schema
                .get_field(field)
                .map_err(|_| TantivyError::InvalidField(field.to_string()))?;
            if !matches!(
                self.schema.get_field_entry(f).field_type(),
                TantivyFieldType::Str(_)
            ) {
                return Err(TantivyError::InvalidField(format!(
                    "field {field} is not a text/string field"
                )));
            }
            let term = Term::from_field_text(f, value);
            self.with_writer(|writer| Ok(writer.delete_term(term)))
        }

        #[scarf(export)]
        pub fn delete_term_u64(&self, field: &str, value: u64) -> Result<u64, TantivyError> {
            let f = self
                .schema
                .get_field(field)
                .map_err(|_| TantivyError::InvalidField(field.to_string()))?;
            if !matches!(
                self.schema.get_field_entry(f).field_type(),
                TantivyFieldType::U64(_)
            ) {
                return Err(TantivyError::InvalidField(format!(
                    "field {field} is not a u64 field"
                )));
            }
            let term = Term::from_field_u64(f, value);
            self.with_writer(|writer| Ok(writer.delete_term(term)))
        }

        #[scarf(export)]
        pub fn commit(&self) -> Result<u64, TantivyError> {
            self.with_writer(|writer| {
                writer
                    .commit()
                    .map_err(|e| TantivyError::Index(e.to_string()))
            })
        }

        #[scarf(export)]
        pub fn rollback(&self) -> Result<u64, TantivyError> {
            self.with_writer(|writer| {
                writer
                    .rollback()
                    .map_err(|e| TantivyError::Index(e.to_string()))
            })
        }

        #[scarf(export)]
        pub fn wait_merging_threads(&self) -> Result<(), TantivyError> {
            let mut guard = self.inner.lock().map_err(|_| TantivyError::WriterClosed)?;
            let Some(writer) = guard.take() else {
                return Err(TantivyError::WriterClosed);
            };
            writer
                .wait_merging_threads()
                .map_err(|e| TantivyError::Index(e.to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::tantivy::{FieldEntry, FieldSpec, FieldType, Index, Schema, TantivyError, Value};

    fn sample_schema() -> Schema {
        Schema::build(vec![
            FieldSpec {
                name: "id".to_string(),
                field_type: FieldType::U64,
                stored: true,
                indexed: true,
                fast: true,
            },
            FieldSpec {
                name: "slug".to_string(),
                field_type: FieldType::String,
                stored: true,
                indexed: true,
                fast: false,
            },
            FieldSpec {
                name: "title".to_string(),
                field_type: FieldType::Text,
                stored: true,
                indexed: true,
                fast: false,
            },
            FieldSpec {
                name: "body".to_string(),
                field_type: FieldType::Text,
                stored: true,
                indexed: true,
                fast: false,
            },
        ])
        .unwrap()
    }

    #[test]
    fn in_ram_index_search_and_delete() {
        let schema = sample_schema();
        let index = Index::open_in_ram(&schema).unwrap();
        let writer = index.writer(15_000_000).unwrap();

        writer
            .add_document(vec![
                FieldEntry {
                    field: "id".to_string(),
                    value: Value::U64(1),
                },
                FieldEntry {
                    field: "slug".to_string(),
                    value: Value::Text("doc-1".to_string()),
                },
                FieldEntry {
                    field: "title".to_string(),
                    value: Value::Text("Zero CGO Rust Search".to_string()),
                },
                FieldEntry {
                    field: "body".to_string(),
                    value: Value::Text("Fast embedded search with zero cgo and rust".to_string()),
                },
            ])
            .unwrap();

        writer
            .add_document(vec![
                FieldEntry {
                    field: "id".to_string(),
                    value: Value::U64(2),
                },
                FieldEntry {
                    field: "slug".to_string(),
                    value: Value::Text("doc-2".to_string()),
                },
                FieldEntry {
                    field: "title".to_string(),
                    value: Value::Text("Another Topic".to_string()),
                },
                FieldEntry {
                    field: "body".to_string(),
                    value: Value::Text("Mentions rust briefly".to_string()),
                },
            ])
            .unwrap();

        writer.commit().unwrap();
        index.reload().unwrap();
        assert_eq!(index.num_docs(), 2);

        let hits = index
            .search(
                "\"zero cgo\" AND rust",
                vec!["title".to_string(), "body".to_string()],
                10,
            )
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].score > 0.0);
        assert!(hits[0].fields.contains(&FieldEntry {
            field: "id".to_string(),
            value: Value::U64(1),
        }));

        writer.delete_term_u64("id", 1).unwrap();
        writer.commit().unwrap();
        index.reload().unwrap();
        assert_eq!(index.num_docs(), 1);

        let err = index
            .search("title:(unclosed", vec!["title".to_string()], 10)
            .unwrap_err();
        assert!(matches!(err, TantivyError::Query(_)));

        writer.wait_merging_threads().unwrap();
        assert_eq!(writer.commit().unwrap_err(), TantivyError::WriterClosed);
    }

    #[test]
    fn on_disk_index_persists_across_reopen() {
        let dir = std::env::temp_dir().join(format!("zerocgo_tantivy_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.to_str().unwrap();

        let schema = sample_schema();
        {
            let index = Index::open_or_create(path, &schema).unwrap();
            let writer = index.writer(15_000_000).unwrap();
            writer
                .add_document(vec![
                    FieldEntry {
                        field: "id".to_string(),
                        value: Value::U64(42),
                    },
                    FieldEntry {
                        field: "slug".to_string(),
                        value: Value::Text("persist".to_string()),
                    },
                    FieldEntry {
                        field: "title".to_string(),
                        value: Value::Text("Persisted Document".to_string()),
                    },
                    FieldEntry {
                        field: "body".to_string(),
                        value: Value::Text("Stored on disk with mmap directory".to_string()),
                    },
                ])
                .unwrap();
            writer.commit().unwrap();
            writer.wait_merging_threads().unwrap();
        }

        let reopened = Index::open_existing(path).unwrap();
        assert_eq!(reopened.num_docs(), 1);
        let hits = reopened
            .search("mmap", vec!["body".to_string()], 5)
            .unwrap();
        assert_eq!(hits.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
