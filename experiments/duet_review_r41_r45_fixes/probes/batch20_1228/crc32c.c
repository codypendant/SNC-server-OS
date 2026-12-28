/* Duet probe helper: CRC-32C (Castagnoli), as rust/src/crc32c.rs, for rulec_check.py via ctypes. */
#include <stddef.h>
#include <stdint.h>
static uint32_t T[256];
static int ready;
uint32_t crc32c(const uint8_t* p, size_t n) {
  if (!ready) {
    for (uint32_t i = 0; i < 256; i++) { uint32_t c = i; for (int k = 0; k < 8; k++) c = c & 1 ? (c >> 1) ^ 0x82F63B78u : c >> 1; T[i] = c; }
    ready = 1;
  }
  uint32_t c = ~0u;
  while (n--) c = T[(c ^ *p++) & 0xff] ^ (c >> 8);
  return ~c;
}
