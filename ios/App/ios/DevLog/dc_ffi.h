// Заголовок для Swift: функции ядра Rust (crates/dc-ffi).
#ifndef DC_FFI_H
#define DC_FFI_H
#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>

void dc_init(void);
// min_level: 0 debug, 1 info, 2 warn, 3 error. Результат освободить через dc_log_free_string.
char *dc_log_snapshot_json(uint8_t min_level);
void dc_log_free_string(char *p);
void dc_log_clear(void);
void dc_log_write(uint8_t level, const char *source, const char *message);
// Писать журнал ещё и в файл (в конец). Старый большой файл уезжает в "<путь>.old".
// Пустая строка выключает запись. Возвращает false, если файл не открылся.
bool dc_log_set_file(const char *path);
void dc_log_disable_file(void);

// ----- редактор сцены -----
typedef struct DcEditor DcEditor;
DcEditor *dc_editor_new(double width, double height, const char *name);
DcEditor *dc_editor_open(const uint8_t *bytes, size_t len, const char *fallback_name);
void dc_editor_free(DcEditor *e);
// Ответы-строки (JSON) освобождать через dc_log_free_string.
char *dc_editor_add_pack(DcEditor *e, const uint8_t *bytes, size_t len);
char *dc_editor_exec(DcEditor *e, const char *cmd);
char *dc_editor_render(DcEditor *e, int32_t mode, int32_t index);
// Байты освобождать через dc_bytes_free(ptr, len).
uint8_t *dc_editor_image(DcEditor *e, const char *id, size_t *out_len);
uint8_t *dc_editor_save(DcEditor *e, size_t *out_len);
void dc_bytes_free(uint8_t *p, size_t len);

// Бинарный кадр (формат описан в crates/dc-editor/src/api.rs, encode_frame).
// mode: 0 — ключевой кадр редактора (с точками), 1 — кадр воспроизведения index. Освободить dc_bytes_free.
uint8_t *dc_editor_render_bin(DcEditor *e, int32_t mode, int32_t index, size_t *out_len);
// kind: 0 — «ключ|файл» картинки, 1 — имя юнита. Освободить dc_log_free_string.
char *dc_editor_name(DcEditor *e, int32_t kind, uint32_t id);
uint8_t *dc_editor_image_by_id(DcEditor *e, uint32_t id, size_t *out_len);
// PNG логотипа пака из .atp (может отсутствовать — тогда NULL). Освободить dc_bytes_free.
uint8_t *dc_editor_pack_logo(DcEditor *e, const char *pack_name, size_t *out_len);
#endif
