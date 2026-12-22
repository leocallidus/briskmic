/* briskmic Windows system audio component contract, version 1.
 * This header is the build-time interface between the user-mode client and
 * the isolated signed kernel/driver package. The driver is built and signed
 * outside the normal cargo tree (WDK + Microsoft attestation/WHQL required).
 */
#ifndef BRISKMIC_AUDIO_H
#define BRISKMIC_AUDIO_H
#include <stdint.h>

#define BRISKMIC_CONTRACT_VERSION 1u
#define BRISKMIC_SAMPLE_RATE 48000u
#define BRISKMIC_FRAME_SAMPLES 240u
#define BRISKMIC_MAX_FRAME_BYTES 960u
#define BRISKMIC_MAX_QUEUE_FRAMES 64u
#define BRISKMIC_RING_BYTES (BRISKMIC_MAX_QUEUE_FRAMES * BRISKMIC_MAX_FRAME_BYTES)

#define BRISKMIC_MIC_NAME L"briskmic Microphone"
#define BRISKMIC_SPEAKERS_NAME L"briskmic Speakers"

/* Endpoints are permanent system endpoints owned by the signed component.
 * For a user-mode client they are ordinary WASAPI capture/render endpoints
 * with stable role GUIDs; the client sees silence when no session is admitted.
 * The audio bridge between client and driver is a versioned shared memory
 * descriptor plus named events; pointers are never accepted from untrusted
 * memory and every length is bounded by BRISKMIC_RING_BYTES.
 */
typedef enum {
  BRISKMIC_DIR_MIC = 1,
  BRISKMIC_DIR_SPEAKERS = 2
} briskmic_direction_t;

typedef enum {
  BRISKMIC_OPEN_CLOSED = 0,
  BRISKMIC_OPEN_READY = 1,
  BRISKMIC_OPEN_ACTIVE = 2,
  BRISKMIC_OPEN_STOPPING = 3
} briskmic_open_state_t;

typedef struct {
  uint32_t version;          /* must equal BRISKMIC_CONTRACT_VERSION */
  uint32_t direction;        /* 1 mic (mono), 2 speakers (stereo L/R) */
  uint32_t sample_rate;      /* 48000 only */
  uint32_t frame_samples;    /* 240 */
  uint32_t channels;         /* 1 or 2 */
  uint32_t bytes_per_sample; /* 2 (PCM16 LE) */
  uint32_t max_frames;       /* <= BRISKMIC_MAX_QUEUE_FRAMES */
  uint32_t flags;            /* reserved, must be 0 */
  uint64_t session_nonce;    /* client session handle, 0 = closed */
  uint64_t generation;       /* route generation */
  uint64_t data_offset;      /* byte offset within descriptor, bounds checked */
  uint64_t data_bytes;       /* <= BRISKMIC_RING_BYTES */
  uint32_t owner_pid;        /* opening user process */
  uint32_t owner_session;    /* Windows session id */
} briskmic_descriptor_t;

/* Required behavior (verified by contract tests and HLK test bench):
 *  - reject any descriptor with unknown version, non-48000 rate, wrong
 *    channels/direction, flags != 0, overflow, bytes_per_sample != 2 or len
 *    beyond BRISKMIC_RING_BYTES;
 *  - accept PCM only from the owning user/session; never share PCM between
 *    user profiles or sessions;
 *  - on owner exit, session lock, sleep/hibernate, or missing heartbeat for
 *    3000 ms: close admission, fill capture with zeros, discard render data;
 *  - render endpoint discards all incoming sound when no client is active and
 *    never routes it to another physical output;
 *  - capture endpoint never opens a physical microphone mix;
 *  - endpoint names are exactly BRISKMIC_MIC_NAME / BRISKMIC_SPEAKERS_NAME;
 *    uninstall removes only endpoints registered by this package.
 */
#endif
