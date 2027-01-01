# Reference harness Makefile (Issue #4, SUPERVISION.md 5.3).
#
#   make -C ref            build the harness (-O2)
#   make -C ref golden     (re)generate verify/golden/ raw dumps + manifest.json
#   make -C ref check       regenerate and verify the committed goldens match
#   make -C ref check-extract  verify the kernel extract is verbatim vs baseline
#   make -C ref check-headers verify stubbed LiteGlow.h constants match baseline
#   make -C ref determinism   run the harness and require repeat jitter == 0

CXX ?= g++
# -ffp-contract=off is the reference contract: GCC's default contraction
# differs per platform (sep_color CI evidence), so the harness pins
# non-contracted IEEE semantics (SUPERVISION cross-cutting ruling).
CXXFLAGS ?= -O2 -std=c++17 -Wall -Wextra -ffp-contract=off
REPO_ROOT := $(dir $(abspath $(lastword $(MAKEFILE_LIST))))..
GOLDEN_DIR ?= $(REPO_ROOT)/verify/golden
# Comparison baseline recorded in Issue #4 ("調査時点の master").
export LITEGLOW_BASELINE_SHA ?= a0a4d89

HARNESS_SRC := harness.cpp liteglow_kernel_extracted.inc sha256.h ae_stub/ae_stub.h

.PHONY: all golden check check-extract check-headers determinism clean

all: ref_harness

ref_harness: $(HARNESS_SRC)
	$(CXX) $(CXXFLAGS) -I. -o $@ harness.cpp

golden: ref_harness
	@mkdir -p $(GOLDEN_DIR)
	./ref_harness $(GOLDEN_DIR) --baseline-sha $(LITEGLOW_BASELINE_SHA)

determinism: golden
	@echo "determinism: see harness stdout above (repeat mismatches must be 0)"

check: golden
	@cd $(REPO_ROOT) && git diff --exit-code --stat -- verify/golden \
	  && echo "golden check: committed goldens reproduce byte-identically" \
	  || { echo "golden check: DRIFT — regenerate with 'make -C ref golden'"; exit 1; }

check-extract:
	@cd $(REPO_ROOT) && mkdir -p .tmp && ./ref/extract_kernel.sh .tmp/extract_verify.inc >/dev/null \
	  && diff -q .tmp/extract_verify.inc ref/liteglow_kernel_extracted.inc \
	  && echo "extract check: verbatim vs $(LITEGLOW_BASELINE_SHA):LiteGlow.cpp OK" \
	  || { echo "extract check: MISMATCH — rerun ref/extract_kernel.sh"; exit 1; }

# The stub re-declares the LiteGlow.h macros the extract references; assert
# their values against the baseline header so the stub cannot silently drift.
check-headers:
	@cd $(REPO_ROOT) && ok=1; \
	for m in STRENGTH_MIN STRENGTH_MAX RADIUS_MIN RADIUS_MAX THRESHOLD_MIN THRESHOLD_MAX \
	         QUALITY_LOW QUALITY_MEDIUM QUALITY_HIGH QUALITY_NUM_CHOICES \
	         BLEND_MODE_SCREEN BLEND_MODE_ADD BLEND_MODE_NORMAL \
	         BLOOM_INTENSITY_MIN BLOOM_INTENSITY_MAX KNEE_MIN KNEE_MAX; do \
	  a=$$(git show $(LITEGLOW_BASELINE_SHA):LiteGlow.h | grep -m1 "^#define $$m" | awk '{print $$3}' || true); \
	  b=$$(grep -m1 "^#define $$m" ref/ae_stub/ae_stub.h | awk '{print $$3}' || true); \
	  if [ "$$a" != "$$b" ]; then echo "header drift: $$m: [$$a] vs stub [$$b]"; ok=0; fi; \
	done; \
	if [ $$ok -eq 1 ]; then echo "header check: stub constants match LiteGlow.h@$(LITEGLOW_BASELINE_SHA)"; \
	else exit 1; fi

clean:
	rm -f ref_harness
