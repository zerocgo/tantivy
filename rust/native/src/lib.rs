mod cjk_tokenizer {
    use tantivy::tokenizer::{Token, TokenStream, Tokenizer};

    pub const CJK_BIGRAM_TOKENIZER_NAME: &str = "cjk_bigram";

    /// Pure-Rust tokenizer that emits lowercased non-CJK alphanumeric words
    /// and overlapping 2-character bigrams (with a single-character fallback
    /// for 1-character runs) across CJK Unified Ideographs, Hiragana,
    /// Katakana, Hangul, and Bopomofo.
    #[derive(Clone, Default)]
    pub struct CjkBigramTokenizer {
        token: Token,
    }

    pub struct CjkBigramTokenStream<'a> {
        text: &'a str,
        offset: usize,
        prev_cjk: Option<(usize, char)>,
        next_position: usize,
        token: &'a mut Token,
    }

    fn is_cjk(c: char) -> bool {
        matches!(
            c,
            '\u{1100}'..='\u{11FF}'
                | '\u{3040}'..='\u{309F}'
                | '\u{30A0}'..='\u{30FF}'
                | '\u{3100}'..='\u{312F}'
                | '\u{3130}'..='\u{318F}'
                | '\u{31F0}'..='\u{31FF}'
                | '\u{3400}'..='\u{4DBF}'
                | '\u{4E00}'..='\u{9FFF}'
                | '\u{AC00}'..='\u{D7AF}'
                | '\u{F900}'..='\u{FAFF}'
                | '\u{FF65}'..='\u{FF9F}'
                | '\u{20000}'..='\u{2CEAF}'
                | '\u{2CEB0}'..='\u{2EBEF}'
                | '\u{2F800}'..='\u{2FA1F}'
                | '\u{30000}'..='\u{323AF}'
        )
    }

    impl Tokenizer for CjkBigramTokenizer {
        type TokenStream<'a> = CjkBigramTokenStream<'a>;

        fn token_stream<'a>(&'a mut self, text: &'a str) -> Self::TokenStream<'a> {
            self.token.reset();
            CjkBigramTokenStream {
                text,
                offset: 0,
                prev_cjk: None,
                next_position: 0,
                token: &mut self.token,
            }
        }
    }

    impl TokenStream for CjkBigramTokenStream<'_> {
        fn advance(&mut self) -> bool {
            self.token.text.clear();

            loop {
                if let Some((prev_start, prev_char)) = self.prev_cjk {
                    let rest = &self.text[self.offset..];
                    if let Some(next_char) = rest.chars().next()
                        && is_cjk(next_char)
                    {
                        let next_start = self.offset;
                        let next_end = next_start + next_char.len_utf8();
                        self.token.text.push(prev_char);
                        self.token.text.push(next_char);
                        self.token.offset_from = prev_start;
                        self.token.offset_to = next_end;
                        self.token.position = self.next_position;
                        self.token.position_length = 1;
                        self.next_position += 1;
                        self.offset = next_end;
                        self.prev_cjk = Some((next_start, next_char));
                        return true;
                    }
                    self.prev_cjk = None;
                }

                let rest = &self.text[self.offset..];
                let Some(ch) = rest.chars().next() else {
                    return false;
                };
                let start = self.offset;
                let char_end = start + ch.len_utf8();

                if is_cjk(ch) {
                    let after = &self.text[char_end..];
                    if let Some(next_char) = after.chars().next()
                        && is_cjk(next_char)
                    {
                        let next_end = char_end + next_char.len_utf8();
                        self.token.text.push(ch);
                        self.token.text.push(next_char);
                        self.token.offset_from = start;
                        self.token.offset_to = next_end;
                        self.token.position = self.next_position;
                        self.token.position_length = 1;
                        self.next_position += 1;
                        self.offset = next_end;
                        self.prev_cjk = Some((char_end, next_char));
                        return true;
                    }

                    self.token.text.push(ch);
                    self.token.offset_from = start;
                    self.token.offset_to = char_end;
                    self.token.position = self.next_position;
                    self.token.position_length = 1;
                    self.next_position += 1;
                    self.offset = char_end;
                    return true;
                }

                if ch.is_alphanumeric() {
                    let mut end = char_end;
                    for next_ch in self.text[char_end..].chars() {
                        if next_ch.is_alphanumeric() && !is_cjk(next_ch) {
                            end += next_ch.len_utf8();
                        } else {
                            break;
                        }
                    }
                    for word_ch in self.text[start..end].chars() {
                        for lc in word_ch.to_lowercase() {
                            self.token.text.push(lc);
                        }
                    }
                    self.token.offset_from = start;
                    self.token.offset_to = end;
                    self.token.position = self.next_position;
                    self.token.position_length = 1;
                    self.next_position += 1;
                    self.offset = end;
                    return true;
                }

                self.offset = char_end;
            }
        }

        fn token(&self) -> &Token {
            self.token
        }

        fn token_mut(&mut self) -> &mut Token {
            self.token
        }
    }
}

#[allow(clippy::needless_pass_by_value)]
#[scarf::bridge]
pub mod tantivy {
    use std::collections::HashSet;
    use std::fs;
    use std::sync::Mutex;

    use ::tantivy::collector::{Count, FacetCollector, TopDocs};
    use ::tantivy::directory::MmapDirectory;
    use ::tantivy::query::{AllQuery, FuzzyTermQuery, Query, QueryParser};
    use ::tantivy::schema::document::ReferenceValueLeaf;
    use ::tantivy::schema::{
        BytesOptions, DateOptions, Facet, FacetOptions, Field, FieldType as TantivyFieldType,
        IndexRecordOption, NumericOptions, Schema as TantivySchema, TantivyDocument,
        TextFieldIndexing, TextOptions, Value as TantivyValue,
    };
    use ::tantivy::snippet::SnippetGenerator;
    use ::tantivy::{
        DateTime, DocAddress, Index as TantivyIndex, IndexReader,
        IndexWriter as TantivyIndexWriter, Order, ReloadPolicy, Searcher, Term,
    };

    use crate::cjk_tokenizer::{CJK_BIGRAM_TOKENIZER_NAME, CjkBigramTokenizer};

    #[scarf(export)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum FieldType {
        Text,
        String,
        U64,
        I64,
        F64,
        Date,
        Bytes,
        Facet,
    }

    #[scarf(export)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum TokenizerKind {
        #[default]
        Default,
        Raw,
        Whitespace,
        CjkBigram,
    }

    impl TokenizerKind {
        const fn as_name(self) -> &'static str {
            match self {
                Self::Default => "default",
                Self::Raw => "raw",
                Self::Whitespace => "whitespace",
                Self::CjkBigram => CJK_BIGRAM_TOKENIZER_NAME,
            }
        }
    }

    #[scarf(export)]
    #[derive(Clone, Debug, PartialEq)]
    pub enum Value {
        Text(String),
        U64(u64),
        I64(i64),
        F64(f64),
        Date(i64),
        Bytes(Vec<u8>),
        Facet(String),
    }

    #[scarf(record)]
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct FieldSpec {
        pub name: String,
        pub field_type: FieldType,
        pub tokenizer: TokenizerKind,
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
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct SearchOptions {
        pub limit: usize,
        pub offset: usize,
        pub sort_by: Option<String>,
        pub sort_desc: bool,
        pub highlight_field: Option<String>,
        pub highlight_max_chars: usize,
    }

    #[scarf(record)]
    #[derive(Clone, Debug, PartialEq)]
    pub struct SearchHit {
        pub score: f32,
        pub doc_id: u32,
        pub fields: Vec<FieldEntry>,
        pub snippet: Option<String>,
    }

    #[scarf(record)]
    #[derive(Clone, Debug, PartialEq)]
    pub struct SearchResult {
        pub total_hits: usize,
        pub hits: Vec<SearchHit>,
    }

    #[scarf(record)]
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct FacetCount {
        pub path: String,
        pub count: u64,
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

    #[derive(Clone, Copy)]
    enum SortFieldKind {
        U64,
        I64,
        F64,
        Date,
        Str,
    }

    fn register_tokenizers(index: &TantivyIndex) {
        index
            .tokenizers()
            .register(CJK_BIGRAM_TOKENIZER_NAME, CjkBigramTokenizer::default());
    }

    fn build_reader(index: &TantivyIndex) -> Result<IndexReader, TantivyError> {
        index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()
            .map_err(|e| TantivyError::Index(e.to_string()))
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

    fn date_options(stored: bool, indexed: bool, fast: bool) -> DateOptions {
        let mut opts = DateOptions::default();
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

    fn bytes_options(stored: bool, indexed: bool, fast: bool) -> BytesOptions {
        let mut opts = BytesOptions::default();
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

    fn validate_sort_field(
        schema: &TantivySchema,
        name: &str,
    ) -> Result<SortFieldKind, TantivyError> {
        let field = schema
            .get_field(name)
            .map_err(|_| TantivyError::InvalidField(name.to_string()))?;
        match schema.get_field_entry(field).field_type() {
            TantivyFieldType::U64(opts) if opts.is_fast() => Ok(SortFieldKind::U64),
            TantivyFieldType::I64(opts) if opts.is_fast() => Ok(SortFieldKind::I64),
            TantivyFieldType::F64(opts) if opts.is_fast() => Ok(SortFieldKind::F64),
            TantivyFieldType::Date(opts) if opts.is_fast() => Ok(SortFieldKind::Date),
            TantivyFieldType::Str(opts) if opts.is_fast() => Ok(SortFieldKind::Str),
            _ => Err(TantivyError::InvalidField(format!(
                "field {name} is not a sortable fast field"
            ))),
        }
    }

    fn extract_search_hit(
        searcher: &Searcher,
        schema: &TantivySchema,
        score: f32,
        doc_address: DocAddress,
        snippet_generator: Option<&SnippetGenerator>,
    ) -> Result<SearchHit, TantivyError> {
        let doc: TantivyDocument = searcher
            .doc(doc_address)
            .map_err(|e| TantivyError::Index(e.to_string()))?;
        let mut entries = Vec::new();
        for (field, val) in doc.field_values() {
            let name = schema.get_field_name(field).to_string();
            let converted = match val.as_leaf() {
                Some(ReferenceValueLeaf::Str(s)) => Some(Value::Text(s.to_string())),
                Some(ReferenceValueLeaf::U64(v)) => Some(Value::U64(v)),
                Some(ReferenceValueLeaf::I64(v)) => Some(Value::I64(v)),
                Some(ReferenceValueLeaf::F64(v)) => Some(Value::F64(v)),
                Some(ReferenceValueLeaf::Date(dt)) => Some(Value::Date(dt.into_timestamp_secs())),
                Some(ReferenceValueLeaf::Bytes(b)) => Some(Value::Bytes(b.to_vec())),
                Some(ReferenceValueLeaf::Facet(encoded)) => {
                    Facet::from_encoded(encoded.as_bytes().to_vec())
                        .ok()
                        .map(|facet| Value::Facet(facet.to_path_string()))
                }
                _ => None,
            };
            if let Some(value) = converted {
                entries.push(FieldEntry { field: name, value });
            }
        }
        let snippet = snippet_generator.and_then(|generator| {
            let s = generator.snippet_from_doc(&doc);
            if s.is_empty() {
                None
            } else {
                Some(s.to_html())
            }
        });
        Ok(SearchHit {
            score,
            doc_id: doc_address.doc_id,
            fields: entries,
            snippet,
        })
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
                                    .set_tokenizer(spec.tokenizer.as_name())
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
                    FieldType::Date => {
                        let opts = date_options(spec.stored, spec.indexed, spec.fast);
                        builder.add_date_field(&spec.name, opts);
                    }
                    FieldType::Bytes => {
                        let opts = bytes_options(spec.stored, spec.indexed, spec.fast);
                        builder.add_bytes_field(&spec.name, opts);
                    }
                    FieldType::Facet => {
                        let mut opts = FacetOptions::default();
                        if spec.stored {
                            opts = opts.set_stored();
                        }
                        builder.add_facet_field(&spec.name, opts);
                    }
                }
            }

            Ok(Self {
                inner: builder.build(),
            })
        }
    }

    impl Index {
        fn resolve_fields(
            schema: &TantivySchema,
            field_names: &[String],
        ) -> Result<Vec<Field>, TantivyError> {
            let mut fields = Vec::with_capacity(field_names.len());
            for name in field_names {
                let field = schema
                    .get_field(name)
                    .map_err(|_| TantivyError::InvalidField(name.clone()))?;
                fields.push(field);
            }
            Ok(fields)
        }

        fn parse_query(
            &self,
            schema: &TantivySchema,
            query: &str,
            default_fields: &[String],
        ) -> Result<Box<dyn Query>, TantivyError> {
            let fields = Self::resolve_fields(schema, default_fields)?;
            let parser = QueryParser::for_index(&self.inner, fields);
            parser
                .parse_query(query)
                .map_err(|e| TantivyError::Query(e.to_string()))
        }

        #[scarf(export)]
        pub fn open_in_ram(schema: &Schema) -> Result<Self, TantivyError> {
            let inner = TantivyIndex::create_in_ram(schema.inner.clone());
            register_tokenizers(&inner);
            let reader = build_reader(&inner)?;
            Ok(Self { inner, reader })
        }

        #[scarf(export)]
        pub fn open_or_create(path: &str, schema: &Schema) -> Result<Self, TantivyError> {
            fs::create_dir_all(path).map_err(|e| TantivyError::Index(e.to_string()))?;
            let dir = MmapDirectory::open(path).map_err(|e| TantivyError::Index(e.to_string()))?;
            let inner = TantivyIndex::open_or_create(dir, schema.inner.clone())
                .map_err(|e| TantivyError::Index(e.to_string()))?;
            register_tokenizers(&inner);
            let reader = build_reader(&inner)?;
            Ok(Self { inner, reader })
        }

        #[scarf(export)]
        pub fn open_existing(path: &str) -> Result<Self, TantivyError> {
            let inner =
                TantivyIndex::open_in_dir(path).map_err(|e| TantivyError::Index(e.to_string()))?;
            register_tokenizers(&inner);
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
            let parsed = self.parse_query(&schema, query, &default_fields)?;

            if limit == 0 {
                return Ok(Vec::new());
            }

            let searcher = self.reader.searcher();
            let top_docs = searcher
                .search(&parsed, &TopDocs::with_limit(limit).order_by_score())
                .map_err(|e| TantivyError::Query(e.to_string()))?;

            let mut hits = Vec::with_capacity(top_docs.len());
            for (score, doc_address) in top_docs {
                hits.push(extract_search_hit(
                    &searcher,
                    &schema,
                    score,
                    doc_address,
                    None,
                )?);
            }

            Ok(hits)
        }

        #[scarf(export)]
        pub fn search_with_options(
            &self,
            query: &str,
            default_fields: Vec<String>,
            opts: SearchOptions,
        ) -> Result<SearchResult, TantivyError> {
            let schema = self.inner.schema();
            let parsed = self.parse_query(&schema, query, &default_fields)?;
            let searcher = self.reader.searcher();

            let snippet_generator = if let Some(ref field_name) = opts.highlight_field {
                let field = schema
                    .get_field(field_name)
                    .map_err(|_| TantivyError::InvalidField(field_name.clone()))?;
                let mut generator = SnippetGenerator::create(&searcher, &*parsed, field)
                    .map_err(|e| TantivyError::InvalidField(e.to_string()))?;
                if opts.highlight_max_chars > 0 {
                    generator.set_max_num_chars(opts.highlight_max_chars);
                }
                Some(generator)
            } else {
                None
            };

            let (scored_docs, total_hits): (Vec<(f32, DocAddress)>, usize) = if opts.limit == 0 {
                if let Some(ref sort_name) = opts.sort_by {
                    let _ = validate_sort_field(&schema, sort_name)?;
                }
                let total = searcher
                    .search(&parsed, &Count)
                    .map_err(|e| TantivyError::Query(e.to_string()))?;
                (Vec::new(), total)
            } else if let Some(ref sort_name) = opts.sort_by {
                let sort_kind = validate_sort_field(&schema, sort_name)?;
                let order = if opts.sort_desc {
                    Order::Desc
                } else {
                    Order::Asc
                };
                let top = TopDocs::with_limit(opts.limit).and_offset(opts.offset);
                match sort_kind {
                    SortFieldKind::U64 => {
                        let (docs, total) = searcher
                            .search(
                                &parsed,
                                &(top.order_by_fast_field::<u64>(sort_name, order), Count),
                            )
                            .map_err(|e| TantivyError::Query(e.to_string()))?;
                        (
                            docs.into_iter().map(|(_, addr)| (0.0, addr)).collect(),
                            total,
                        )
                    }
                    SortFieldKind::I64 => {
                        let (docs, total) = searcher
                            .search(
                                &parsed,
                                &(top.order_by_fast_field::<i64>(sort_name, order), Count),
                            )
                            .map_err(|e| TantivyError::Query(e.to_string()))?;
                        (
                            docs.into_iter().map(|(_, addr)| (0.0, addr)).collect(),
                            total,
                        )
                    }
                    SortFieldKind::F64 => {
                        let (docs, total) = searcher
                            .search(
                                &parsed,
                                &(top.order_by_fast_field::<f64>(sort_name, order), Count),
                            )
                            .map_err(|e| TantivyError::Query(e.to_string()))?;
                        (
                            docs.into_iter().map(|(_, addr)| (0.0, addr)).collect(),
                            total,
                        )
                    }
                    SortFieldKind::Date => {
                        let (docs, total) = searcher
                            .search(
                                &parsed,
                                &(top.order_by_fast_field::<DateTime>(sort_name, order), Count),
                            )
                            .map_err(|e| TantivyError::Query(e.to_string()))?;
                        (
                            docs.into_iter().map(|(_, addr)| (0.0, addr)).collect(),
                            total,
                        )
                    }
                    SortFieldKind::Str => {
                        let (docs, total) = searcher
                            .search(
                                &parsed,
                                &(top.order_by_string_fast_field(sort_name, order), Count),
                            )
                            .map_err(|e| TantivyError::Query(e.to_string()))?;
                        (
                            docs.into_iter().map(|(_, addr)| (0.0, addr)).collect(),
                            total,
                        )
                    }
                }
            } else {
                let top = TopDocs::with_limit(opts.limit).and_offset(opts.offset);
                searcher
                    .search(&parsed, &(top.order_by_score(), Count))
                    .map_err(|e| TantivyError::Query(e.to_string()))?
            };

            let mut hits = Vec::with_capacity(scored_docs.len());
            for (score, doc_address) in scored_docs {
                hits.push(extract_search_hit(
                    &searcher,
                    &schema,
                    score,
                    doc_address,
                    snippet_generator.as_ref(),
                )?);
            }

            Ok(SearchResult { total_hits, hits })
        }

        #[scarf(export)]
        pub fn fuzzy_search(
            &self,
            field: &str,
            term: &str,
            distance: u8,
            transposition_cost_one: bool,
            limit: usize,
        ) -> Result<Vec<SearchHit>, TantivyError> {
            let schema = self.inner.schema();
            let f = schema
                .get_field(field)
                .map_err(|_| TantivyError::InvalidField(field.to_string()))?;
            let tokenizer_name = match schema.get_field_entry(f).field_type() {
                TantivyFieldType::Str(opts) => {
                    let Some(indexing) = opts.get_indexing_options() else {
                        return Err(TantivyError::InvalidField(format!(
                            "field {field} is not indexed"
                        )));
                    };
                    indexing.tokenizer()
                }
                _ => {
                    return Err(TantivyError::InvalidField(format!(
                        "field {field} is not a text/string field"
                    )));
                }
            };

            let normalized = if matches!(tokenizer_name, "default" | CJK_BIGRAM_TOKENIZER_NAME) {
                term.to_lowercase()
            } else {
                term.to_string()
            };

            let query = FuzzyTermQuery::new(
                Term::from_field_text(f, &normalized),
                distance,
                transposition_cost_one,
            );
            let _ = query
                .automaton()
                .map_err(|e| TantivyError::Query(e.to_string()))?;

            if limit == 0 {
                return Ok(Vec::new());
            }

            let searcher = self.reader.searcher();
            let top_docs = searcher
                .search(&query, &TopDocs::with_limit(limit).order_by_score())
                .map_err(|e| TantivyError::Query(e.to_string()))?;

            let mut hits = Vec::with_capacity(top_docs.len());
            for (score, doc_address) in top_docs {
                hits.push(extract_search_hit(
                    &searcher,
                    &schema,
                    score,
                    doc_address,
                    None,
                )?);
            }

            Ok(hits)
        }

        #[scarf(export)]
        pub fn facet_counts(
            &self,
            query: &str,
            default_fields: Vec<String>,
            facet_field: &str,
            facet_prefix: &str,
        ) -> Result<Vec<FacetCount>, TantivyError> {
            let schema = self.inner.schema();
            let field = schema
                .get_field(facet_field)
                .map_err(|_| TantivyError::InvalidField(facet_field.to_string()))?;
            if !matches!(
                schema.get_field_entry(field).field_type(),
                TantivyFieldType::Facet(_)
            ) {
                return Err(TantivyError::InvalidField(format!(
                    "field {facet_field} is not a facet field"
                )));
            }

            let prefix = Facet::from_text(facet_prefix).map_err(|e| {
                TantivyError::Query(format!("invalid facet prefix {facet_prefix:?}: {e}"))
            })?;

            let parsed: Box<dyn Query> = if query.trim().is_empty() {
                let _ = Self::resolve_fields(&schema, &default_fields)?;
                Box::new(AllQuery)
            } else {
                self.parse_query(&schema, query, &default_fields)?
            };

            let mut collector = FacetCollector::for_field(facet_field);
            collector.add_facet(prefix.clone());

            let searcher = self.reader.searcher();
            let counts = searcher
                .search(&parsed, &collector)
                .map_err(|e| TantivyError::Query(e.to_string()))?;

            let results = counts
                .get(prefix)
                .map(|(facet, count)| FacetCount {
                    path: facet.to_path_string(),
                    count,
                })
                .collect();

            Ok(results)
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
                    (TantivyFieldType::Date(_), Value::Date(ts)) => {
                        if ts.checked_mul(1_000_000_000).is_none() {
                            return Err(TantivyError::InvalidField(format!(
                                "timestamp out of range for field {}",
                                entry.field
                            )));
                        }
                        doc.add_date(field, DateTime::from_timestamp_secs(ts));
                    }
                    (TantivyFieldType::Bytes(_), Value::Bytes(b)) => doc.add_bytes(field, &b),
                    (TantivyFieldType::Facet(_), Value::Facet(path)) => {
                        let facet = Facet::from_text(&path).map_err(|e| {
                            TantivyError::InvalidField(format!(
                                "invalid facet path for field {}: {e}",
                                entry.field
                            ))
                        })?;
                        doc.add_facet(field, facet);
                    }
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
    use ::tantivy::tokenizer::{TokenStream, Tokenizer};

    use super::cjk_tokenizer::CjkBigramTokenizer;
    use super::tantivy::{
        FacetCount, FieldEntry, FieldSpec, FieldType, Index, Schema, SearchOptions, TantivyError,
        TokenizerKind, Value,
    };

    fn field_spec(
        name: &str,
        field_type: FieldType,
        tokenizer: TokenizerKind,
        stored: bool,
        indexed: bool,
        fast: bool,
    ) -> FieldSpec {
        FieldSpec {
            name: name.to_string(),
            field_type,
            tokenizer,
            stored,
            indexed,
            fast,
        }
    }

    fn sample_schema() -> Schema {
        Schema::build(vec![
            field_spec(
                "id",
                FieldType::U64,
                TokenizerKind::Default,
                true,
                true,
                true,
            ),
            field_spec(
                "slug",
                FieldType::String,
                TokenizerKind::Raw,
                true,
                true,
                false,
            ),
            field_spec(
                "title",
                FieldType::Text,
                TokenizerKind::Default,
                true,
                true,
                false,
            ),
            field_spec(
                "body",
                FieldType::Text,
                TokenizerKind::Default,
                true,
                true,
                false,
            ),
        ])
        .unwrap()
    }

    #[test]
    fn cjk_bigram_tokenizer_handles_cjk_latin_and_single_chars() {
        let mut tok = CjkBigramTokenizer::default();
        let mut stream = tok.token_stream("零拷贝 Rust 全文检索 Go 中!");
        let mut tokens = Vec::new();
        while stream.advance() {
            let t = stream.token();
            tokens.push((t.text.clone(), t.position, t.offset_from, t.offset_to));
        }

        let texts: Vec<&str> = tokens.iter().map(|(s, ..)| s.as_str()).collect();
        assert_eq!(
            texts,
            vec!["零拷", "拷贝", "rust", "全文", "文检", "检索", "go", "中"]
        );
        for (i, (_, pos, ..)) in tokens.iter().enumerate() {
            assert_eq!(*pos, i);
        }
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
        assert!(hits[0].snippet.is_none());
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
    fn rich_search_cjk_fuzzy_facets_and_new_field_types() {
        let schema = Schema::build(vec![
            field_spec(
                "id",
                FieldType::U64,
                TokenizerKind::Default,
                true,
                true,
                true,
            ),
            field_spec(
                "title",
                FieldType::Text,
                TokenizerKind::CjkBigram,
                true,
                true,
                false,
            ),
            field_spec(
                "body",
                FieldType::Text,
                TokenizerKind::Default,
                true,
                true,
                false,
            ),
            field_spec(
                "published_at",
                FieldType::Date,
                TokenizerKind::Default,
                true,
                true,
                true,
            ),
            field_spec(
                "payload",
                FieldType::Bytes,
                TokenizerKind::Default,
                true,
                true,
                true,
            ),
            field_spec(
                "category",
                FieldType::Facet,
                TokenizerKind::Default,
                true,
                true,
                true,
            ),
        ])
        .unwrap();

        let index = Index::open_in_ram(&schema).unwrap();
        let writer = index.writer(15_000_000).unwrap();

        writer
            .add_document(vec![
                FieldEntry {
                    field: "id".to_string(),
                    value: Value::U64(1),
                },
                FieldEntry {
                    field: "title".to_string(),
                    value: Value::Text("零拷贝 Rust 全文检索引擎".to_string()),
                },
                FieldEntry {
                    field: "body".to_string(),
                    value: Value::Text(
                        "Tantivy powers fast embedded full-text search in Rust.".to_string(),
                    ),
                },
                FieldEntry {
                    field: "published_at".to_string(),
                    value: Value::Date(1_700_000_100),
                },
                FieldEntry {
                    field: "payload".to_string(),
                    value: Value::Bytes(vec![0xde, 0xad, 0xbe, 0xef]),
                },
                FieldEntry {
                    field: "category".to_string(),
                    value: Value::Facet("/lang/rust".to_string()),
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
                    field: "title".to_string(),
                    value: Value::Text("Go 零拷贝绑定教程".to_string()),
                },
                FieldEntry {
                    field: "body".to_string(),
                    value: Value::Text(
                        "Zero-cgo Go bindings call Tantivy without C toolchains.".to_string(),
                    ),
                },
                FieldEntry {
                    field: "published_at".to_string(),
                    value: Value::Date(1_700_000_300),
                },
                FieldEntry {
                    field: "payload".to_string(),
                    value: Value::Bytes(vec![1, 2, 3]),
                },
                FieldEntry {
                    field: "category".to_string(),
                    value: Value::Facet("/lang/go".to_string()),
                },
            ])
            .unwrap();

        writer
            .add_document(vec![
                FieldEntry {
                    field: "id".to_string(),
                    value: Value::U64(3),
                },
                FieldEntry {
                    field: "title".to_string(),
                    value: Value::Text("高性能 Rust 搜索索引".to_string()),
                },
                FieldEntry {
                    field: "body".to_string(),
                    value: Value::Text(
                        "Pagination, sorting, and snippets with Tantivy in Rust.".to_string(),
                    ),
                },
                FieldEntry {
                    field: "published_at".to_string(),
                    value: Value::Date(1_700_000_200),
                },
                FieldEntry {
                    field: "payload".to_string(),
                    value: Value::Bytes(vec![9, 8]),
                },
                FieldEntry {
                    field: "category".to_string(),
                    value: Value::Facet("/lang/rust".to_string()),
                },
            ])
            .unwrap();

        writer.commit().unwrap();
        index.reload().unwrap();

        // CJK bigram search
        let cjk_hits = index
            .search("全文检索", vec!["title".to_string()], 10)
            .unwrap();
        assert_eq!(cjk_hits.len(), 1);
        assert!(cjk_hits[0].fields.contains(&FieldEntry {
            field: "published_at".to_string(),
            value: Value::Date(1_700_000_100),
        }));
        assert!(cjk_hits[0].fields.contains(&FieldEntry {
            field: "payload".to_string(),
            value: Value::Bytes(vec![0xde, 0xad, 0xbe, 0xef]),
        }));
        assert!(cjk_hits[0].fields.contains(&FieldEntry {
            field: "category".to_string(),
            value: Value::Facet("/lang/rust".to_string()),
        }));

        // Pagination + fast-field date sort + snippet highlight
        let res = index
            .search_with_options(
                "tantivy",
                vec!["body".to_string()],
                SearchOptions {
                    limit: 2,
                    offset: 1,
                    sort_by: Some("published_at".to_string()),
                    sort_desc: true,
                    highlight_field: Some("body".to_string()),
                    highlight_max_chars: 120,
                },
            )
            .unwrap();
        assert_eq!(res.total_hits, 3);
        assert_eq!(res.hits.len(), 2);
        assert!(res.hits[0].fields.contains(&FieldEntry {
            field: "id".to_string(),
            value: Value::U64(3),
        }));
        assert!(res.hits[1].fields.contains(&FieldEntry {
            field: "id".to_string(),
            value: Value::U64(1),
        }));
        let snippet = res.hits[0].snippet.as_deref().unwrap();
        assert!(snippet.contains("<b>Tantivy</b>"), "snippet = {snippet}");

        // Fuzzy search with typo
        let fuzzy = index.fuzzy_search("body", "tamtivy", 1, true, 10).unwrap();
        assert_eq!(fuzzy.len(), 3);

        // Facet counts
        let counts = index
            .facet_counts("tantivy", vec!["body".to_string()], "category", "/lang")
            .unwrap();
        assert_eq!(
            counts,
            vec![
                FacetCount {
                    path: "/lang/go".to_string(),
                    count: 1,
                },
                FacetCount {
                    path: "/lang/rust".to_string(),
                    count: 2,
                },
            ]
        );
    }

    #[test]
    fn on_disk_index_persists_across_reopen() {
        let dir = std::env::temp_dir().join(format!("zerocgo_tantivy_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.to_str().unwrap();

        let schema = Schema::build(vec![
            field_spec(
                "id",
                FieldType::U64,
                TokenizerKind::Default,
                true,
                true,
                true,
            ),
            field_spec(
                "title",
                FieldType::Text,
                TokenizerKind::CjkBigram,
                true,
                true,
                false,
            ),
            field_spec(
                "body",
                FieldType::Text,
                TokenizerKind::Default,
                true,
                true,
                false,
            ),
        ])
        .unwrap();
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
                        field: "title".to_string(),
                        value: Value::Text("持久化零拷贝索引".to_string()),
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
        let cjk_hits = reopened
            .search("零拷贝", vec!["title".to_string()], 5)
            .unwrap();
        assert_eq!(cjk_hits.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
