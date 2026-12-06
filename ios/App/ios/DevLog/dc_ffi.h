// Заголовок для Swift: функции ядра Rust (crates/dc-ffi).
#ifndef DC_FFI_H
#define DC_FFI_H
#include <stdint.h>

void dc_init(void);
// min_level: 0 debug, 1 info, 2 warn, 3 error. Результат освободить через dc_log_free_string.
char *dc_log_snapshot_json(uint8_t min_level);
void dc_log_free_string(char *p);
void dc_log_clear(void);
void dc_log_write(uint8_t level, const char *source, const char *message);
#endif
