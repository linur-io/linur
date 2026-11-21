TARGET := riscv64gc-unknown-none-elf
MODE := release
TARGET_DIR := target/$(TARGET)/$(MODE)
COREUTILS := $(wildcard src/coreutils/*.rs)
TEST_APPS := $(wildcard src/bin/*.rs)
APPS := src/initproc.rs src/sh.rs $(COREUTILS) $(TEST_APPS)
ELFS := $(addprefix $(TARGET_DIR)/,$(basename $(notdir $(APPS))))
TEST_ELFS := $(addprefix $(TARGET_DIR)/,$(basename $(notdir $(TEST_APPS))))

# Stage layout for fs.img: build/stage/ holds each selected app ELF at its
# image path. $(TARGET_DIR)/<bin> is hardlinked into
# cargo's deps cache, so nothing is ever written there after the build.
# $(FS_IMG) lives in build/, outside the stage dir, so it cannot pack itself.
STAGE_DIR := build/stage
FS_IMG := build/fs.img

# The programs that live in /bin in the image, not in its root
# (docs/kernel/userland.md §4).
BIN_APPS := sh $(basename $(notdir $(COREUTILS)))
# Tracked files the image needs outside /bin; each is copied to the stage
# path of the same name.
ETC_FILES := etc/rc

# Binutils straight from rustup's llvm-tools component; cargo-binutils is not needed.
SYSROOT := $(shell rustc --print sysroot)
HOST := $(shell rustc -vV | sed -n 's/^host: //p')
LLVM_BIN := $(SYSROOT)/lib/rustlib/$(HOST)/bin
OBJDUMP := $(LLVM_BIN)/llvm-objdump --arch-name=riscv64
OBJCOPY := $(LLVM_BIN)/llvm-objcopy --binary-architecture=riscv64
CP := cp

TEST ?=

# Check-only preflight: never downloads or mutates the toolchain.
preflight:
	@missing=""; \
	if [ ! -d "$(SYSROOT)/lib/rustlib/$(TARGET)/lib" ]; then missing="$$missing\n  rustup target add $(TARGET)"; fi; \
	if [ ! -d "$(SYSROOT)/lib/rustlib/src/rust/library" ]; then missing="$$missing\n  rustup component add rust-src"; fi; \
	if [ ! -x "$(LLVM_BIN)/llvm-objcopy" ] || [ ! -x "$(LLVM_BIN)/llvm-objdump" ]; then missing="$$missing\n  rustup component add llvm-tools-preview"; fi; \
	if ! command -v clang >/dev/null 2>&1 && ! command -v clang-19 >/dev/null 2>&1 && ! command -v clang-20 >/dev/null 2>&1 && ! command -v clang-21 >/dev/null 2>&1 && ! command -v clang-22 >/dev/null 2>&1; then missing="$$missing\n  install clang (user/build.rs compiles alloc/ with it, docs/kernel/alloc.md 5)"; fi; \
	if [ -n "$$missing" ]; then \
		printf 'error: Rust toolchain is missing pieces (make never downloads anything):%b\n' "$$missing" >&2; \
		echo "run the commands above once, then re-run make." >&2; \
		exit 1; \
	fi

elf: preflight $(APPS)
	@cargo build --release

# TEST=1 boots the whole usertests suite as init; any other TEST names one app
# and boots exactly that app as init, so a single failing test is reproducible.
stage: elf
	@rm -rf $(STAGE_DIR)
	@mkdir -p $(STAGE_DIR)/bin $(STAGE_DIR)/etc
	@$(CP) $(TARGET_DIR)/initproc $(STAGE_DIR)/
	@$(CP) $(addprefix $(TARGET_DIR)/,$(BIN_APPS)) $(STAGE_DIR)/bin/
	@if [ -n "$(TEST)" ]; then $(CP) $(TEST_ELFS) $(STAGE_DIR)/; fi
	@set -e; for file in $(ETC_FILES); do $(CP) $$file $(STAGE_DIR)/$$file; done
	@if [ "$(TEST)" = "1" ]; then \
		$(CP) $(STAGE_DIR)/usertests $(STAGE_DIR)/initproc; \
	elif [ -n "$(TEST)" ]; then \
		if [ ! -f "$(STAGE_DIR)/$(TEST)" ] && [ ! -f "$(STAGE_DIR)/bin/$(TEST)" ]; then \
			echo "error: TEST=$(TEST) is not a user program" >&2; \
			exit 1; \
		fi; \
		if [ "$(TEST)" != "initproc" ]; then \
			if [ -f "$(STAGE_DIR)/bin/$(TEST)" ]; then \
				$(CP) $(STAGE_DIR)/bin/$(TEST) $(STAGE_DIR)/initproc; \
			else \
				$(CP) $(STAGE_DIR)/$(TEST) $(STAGE_DIR)/initproc; \
			fi; \
		fi; \
	fi

binary: elf
	@$(foreach elf, $(ELFS), $(OBJCOPY) $(elf) --strip-all -O binary $(patsubst $(TARGET_DIR)/%, $(TARGET_DIR)/%.bin, $(elf));)

build: binary stage

clean:
	@cargo clean
	@rm -rf build

.PHONY: preflight elf stage binary build clean
