package tantivy

// TextField returns a stored, full-text indexed FieldSpec.
func TextField(name string) FieldSpec {
	return FieldSpec{
		Name:      name,
		FieldType: FieldTypeText{},
		Stored:    true,
		Indexed:   true,
	}
}

// StringField returns a stored, exact-match indexed FieldSpec.
func StringField(name string) FieldSpec {
	return FieldSpec{
		Name:      name,
		FieldType: FieldTypeString{},
		Stored:    true,
		Indexed:   true,
	}
}

// U64Field returns a stored, indexed, fast u64 FieldSpec.
func U64Field(name string) FieldSpec {
	return FieldSpec{
		Name:      name,
		FieldType: FieldTypeU64{},
		Stored:    true,
		Indexed:   true,
		Fast:      true,
	}
}

// I64Field returns a stored, indexed, fast i64 FieldSpec.
func I64Field(name string) FieldSpec {
	return FieldSpec{
		Name:      name,
		FieldType: FieldTypeI64{},
		Stored:    true,
		Indexed:   true,
		Fast:      true,
	}
}

// F64Field returns a stored, indexed, fast f64 FieldSpec.
func F64Field(name string) FieldSpec {
	return FieldSpec{
		Name:      name,
		FieldType: FieldTypeF64{},
		Stored:    true,
		Indexed:   true,
		Fast:      true,
	}
}

// TextEntry creates a text FieldEntry for indexing documents.
func TextEntry(field, v string) FieldEntry {
	return FieldEntry{
		Field: field,
		Value: ValueText{Value: v},
	}
}

// U64Entry creates a u64 FieldEntry for indexing documents.
func U64Entry(field string, v uint64) FieldEntry {
	return FieldEntry{
		Field: field,
		Value: ValueU64{Value: v},
	}
}

// I64Entry creates an i64 FieldEntry for indexing documents.
func I64Entry(field string, v int64) FieldEntry {
	return FieldEntry{
		Field: field,
		Value: ValueI64{Value: v},
	}
}

// F64Entry creates an f64 FieldEntry for indexing documents.
func F64Entry(field string, v float64) FieldEntry {
	return FieldEntry{
		Field: field,
		Value: ValueF64{Value: v},
	}
}

// Text returns the first stored text value for field.
func (h SearchHit) Text(field string) (string, bool) {
	for _, entry := range h.Fields {
		if entry.Field == field {
			if v, ok := entry.Value.(ValueText); ok {
				return v.Value, true
			}
		}
	}
	return "", false
}

// U64 returns the first stored u64 value for field.
func (h SearchHit) U64(field string) (uint64, bool) {
	for _, entry := range h.Fields {
		if entry.Field == field {
			if v, ok := entry.Value.(ValueU64); ok {
				return v.Value, true
			}
		}
	}
	return 0, false
}
