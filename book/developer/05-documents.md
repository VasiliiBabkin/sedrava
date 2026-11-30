# 05. Документы, чистые действия и внешнее хранилище

Экспериментальная глава ветки L-DOC. Document/Blocks — immutable значения Rust с разделяемой памятью. Редактирование создаёт кандидат, не изменяя исходный буфер; существующие правила проверяют допустимость. Размер UTF-8 и число extended grapheme clusters различаются. Для ввода/вывода нужен явный host, для CAS/версий — отдельный доверенный adapter, не pure функция.

```sdr
app "Блоки"
state page = blocks()
persist page
action create:
    page = block_add(page, "h1", "heading", document("Заголовок"))
    page = block_add(page, "p1", "paragraph", document("Текст"))
action edit:
    page = block_replace(page, "p1", document("Новый текст"))
```

ID остаётся тем же, ссылки и другие блоки сохраняются. JSON schema1 для структуры, snapshot schema2 для программы. Объектные версии/поколения/полномочия — другой слой: `Prepared` и `DocumentStore`, CAS, receipt и явная обработка Unknown. Не смешивайте индексы разных версий. Исходная реализация `Arc<str>` не rope; измерения показывают стоимость полного копирования. [Спецификация и исследование](../../docs/L_DOC_NATIVE_PREVIEW.ru.md) · [ТЗ для ОС](../../docs/SEDRAVAOS_L_DOC_STORAGE_TASK.ru.md). Для проверки: `sedrava test examples/documents/structured.sdr`, `python3 scripts/verify_ldoc.py /absolute/path/to/sedrava`. Нативный эксперимент, не промышленная готовность.
