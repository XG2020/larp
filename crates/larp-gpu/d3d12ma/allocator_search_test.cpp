// Standalone Windows regression for the production TLSF allocator's virtual blocks. No GPU needed.
// From a Visual Studio Developer Command Prompt in this directory, run:
// cl /nologo /O2 /DNDEBUG /EHsc /std:c++17 allocator_search_test.cpp D3D12MemAlloc.cpp /Fe:allocator_search_test.exe d3d12.lib dxgi.lib dxguid.lib
// Run allocator_search_test.exe for correctness and add --benchmark for elapsed nanoseconds.

#include "D3D12MemAlloc.h"

#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <vector>

using namespace D3D12MA;

static constexpr UINT64 Piece = 64 << 10;
static constexpr UINT64 Refused = UINT64_MAX;

static void check(bool condition, const char* why) {
    if (!condition) {
        std::fprintf(stderr, "%s\n", why);
        std::exit(1);
    }
}

class Block {
public:
    explicit Block(UINT64 bytes) {
        VIRTUAL_BLOCK_DESC desc = {};
        desc.Size = bytes;
        check(SUCCEEDED(CreateVirtualBlock(&desc, &block_)), "could not create virtual block");
    }

    ~Block() {
        block_->Clear();
        block_->Release();
    }

    Block(const Block&) = delete;
    Block& operator=(const Block&) = delete;

    VirtualAllocation fill(UINT64 bytes, UINT64 expected) {
        VirtualAllocation placed = {};
        check(allocate(bytes, 1, VIRTUAL_ALLOCATION_FLAG_NONE, placed) == expected, "fixture offset differs");
        return placed;
    }

    void free(VirtualAllocation placed) { block_->FreeAllocation(placed); }

    UINT64 probe(UINT64 bytes, UINT64 alignment, VIRTUAL_ALLOCATION_FLAGS flags) {
        VirtualAllocation placed = {};
        const auto offset = allocate(bytes, alignment, flags, placed);
        if (offset != Refused) free(placed);
        return offset;
    }

private:
    UINT64 allocate(UINT64 bytes, UINT64 alignment, VIRTUAL_ALLOCATION_FLAGS flags, VirtualAllocation& placed) {
        VIRTUAL_ALLOCATION_DESC desc = {};
        desc.Size = bytes;
        desc.Alignment = alignment;
        desc.Flags = flags;
        UINT64 offset = Refused;
        const HRESULT status = block_->Allocate(&desc, &placed, &offset);
        if (SUCCEEDED(status)) return offset;
        check(status == E_OUTOFMEMORY, "unexpected allocation failure");
        return Refused;
    }

    VirtualBlock* block_ = nullptr;
};

// Half the memory is free, with every hole bounded on each side by a live allocation or an edge.
static void fragment(Block& block, unsigned pieces) {
    std::vector<VirtualAllocation> taken;
    taken.reserve(pieces);
    for (unsigned i = 0; i < pieces; ++i) taken.push_back(block.fill(Piece, i * Piece));
    for (unsigned i = 0; i < pieces; i += 2) block.free(taken[i]);
}

static void check_fragmented(Block& block, VIRTUAL_ALLOCATION_FLAGS flags) {
    const auto placed = block.probe(Piece, Piece, flags);
    check(placed != Refused && placed % (2 * Piece) == 0, "the allocation should fit an even hole");
    check(block.probe(Piece + 1, Piece, flags) == Refused, "allocation unexpectedly joined disjoint holes");
    check(block.probe(Piece, Piece, flags) == placed, "refusal changed the next placement");
}

static void measure(const char* strategy, const char* trial, Block& block, VIRTUAL_ALLOCATION_FLAGS flags,
                    UINT64 bytes, UINT64 alignment, UINT64 expected, unsigned rounds) {
    using Clock = std::chrono::steady_clock;
    for (unsigned i = 0; i < rounds / 10; ++i) check(block.probe(bytes, alignment, flags) == expected, trial);
    const auto begin = Clock::now();
    for (unsigned i = 0; i < rounds; ++i) check(block.probe(bytes, alignment, flags) == expected, trial);
    const auto elapsed = std::chrono::duration_cast<std::chrono::nanoseconds>(Clock::now() - begin).count();
    std::printf("%s,%s,%u,%lld\n", strategy, trial, rounds, static_cast<long long>(elapsed));
}

int main(int argc, char** argv) {
    check(argc == 1 || (argc == 2 && std::strcmp(argv[1], "--benchmark") == 0), "expected --benchmark or no arguments");
    const bool benchmark = argc == 2;
    constexpr UINT64 KiB = 1024;
    Block sparse(16 * Piece);
    Block large(65536 * Piece);
    fragment(sparse, 16);
    fragment(large, 65536);

    // The first hole can hold 64 KiB by size, but only the later bucket meets 256 KiB alignment.
    Block aligned(512 * KiB);
    aligned.fill(64 * KiB, 0);
    const auto first = aligned.fill(96 * KiB, 64 * KiB);
    aligned.fill(96 * KiB, 160 * KiB);
    const auto second = aligned.fill(128 * KiB, 256 * KiB);
    aligned.fill(128 * KiB, 384 * KiB);
    aligned.free(first);
    aligned.free(second);

    const struct { const char* name; VIRTUAL_ALLOCATION_FLAGS flags; } strategies[] = {
        { "default", VIRTUAL_ALLOCATION_FLAG_NONE },
        { "min-memory", VIRTUAL_ALLOCATION_FLAG_STRATEGY_MIN_MEMORY },
        { "min-time", VIRTUAL_ALLOCATION_FLAG_STRATEGY_MIN_TIME },
    };
    for (const auto& strategy : strategies) {
        const auto flags = strategy.flags;
        check_fragmented(sparse, flags);
        check_fragmented(large, flags);
        check(aligned.probe(Piece, 4 * Piece, flags) == 4 * Piece, "later aligned hole was missed");
        check(aligned.probe(Piece, 8 * Piece, flags) == Refused, "no hole meets this alignment");
        if (benchmark) {
            measure(strategy.name, "sparse-refusal", sparse, flags, 2 * Piece, Piece, Refused, 60000);
            measure(strategy.name, "large-refusal", large, flags, 2 * Piece, Piece, Refused, 2000);
            measure(strategy.name, "aligned-fit", aligned, flags, Piece, 4 * Piece, 4 * Piece, 60000);
        }
    }
}
