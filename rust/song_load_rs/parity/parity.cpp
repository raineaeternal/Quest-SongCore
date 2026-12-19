// Runs the C++ implementations (namespace SongCore) and the Rust-backed ones
// (compiled as SongCoreRust) on the same generated files and compares results.
#include "Utils/Hashing.hpp"
#include "Utils/Sha1Neon.hpp"
#include "Utils/OggVorbis.hpp"
#include "Utils/WavRiff.hpp"

// Declare everything again under the renamed namespace.
#define SongCore SongCoreRust
#include "rust_decls.hpp"
#undef SongCore

#include <bit>
#include <cmath>
#include <cstdio>
#include <fstream>
#include <map>
#include <random>

namespace fs = std::filesystem;
using Bytes = std::string;

static std::mt19937 rng(1234);
static int pick(int n) { return std::uniform_int_distribution<int>(0, n - 1)(rng); }
static bool chance(int percent) { return pick(100) < percent; }
static Bytes noise(size_t n) { Bytes b(n, 0); for (auto& c : b) c = char(pick(256)); return b; }
static void write(fs::path const& p, Bytes const& b) { std::ofstream(p, std::ios::binary) << b; }
template <class T> static Bytes le(T v) { return Bytes(reinterpret_cast<char*>(&v), sizeof(v)); }

static int failures = 0;
static std::map<std::string, int> outcomes;

static void check(bool same, char const* what, int i) {
    if (!same && ++failures <= 20) std::printf("MISMATCH %s case %d\n", what, i);
}

static bool sameFloat(float a, float b) {
    return (std::isnan(a) && std::isnan(b)) || std::bit_cast<uint32_t>(a) == std::bit_cast<uint32_t>(b);
}

static Bytes page(uint8_t flags, int64_t granule, uint32_t serial, Bytes const& body) {
    Bytes lacing;
    size_t left = body.size();
    while (left >= 255 && lacing.size() < 254) { lacing += char(255); left -= 255; }
    lacing += char(std::min<size_t>(left, 255));
    return "OggS" + Bytes(1, 0) + char(flags) + le(granule) + le(serial) + le(uint32_t(0)) +
           le(uint32_t(0)) + char(lacing.size()) + lacing + body;
}

static Bytes vorbisId(uint32_t rate) {
    return "\x01vorbis" + le(uint32_t(0)) + char(2) + le(rate) + noise(14);
}

static Bytes oggCase() {
    uint32_t serial = rng(), rate = chance(3) ? 0 : 8000 + pick(184000);
    Bytes file;
    if (chance(15)) file += page(2, 0, serial + 1, noise(30 + pick(60)));
    if (!chance(3)) file += page(chance(95) ? 2 : 0, 0, serial, chance(95) ? vorbisId(rate) : noise(pick(60)));
    for (int n = pick(chance(20) ? 80 : 5); n > 0; n--)
        file += page(chance(10) ? 4 : 0, chance(15) ? -1 : int64_t(rng()) * pick(1000),
                     chance(85) ? serial : rng(), noise(pick(4000)));
    if (chance(20)) file += noise(pick(chance(10) ? 200000 : 500));
    if (chance(10)) file.resize(pick(file.size() + 1));
    // The C++ reads uninitialized stack memory past a short file, so only
    // mutate files long enough to fill its buffer.
    if (chance(15) && file.size() >= 4096)
        for (int n = 1 + pick(4); n > 0; n--) file[pick(chance(50) ? 100 : file.size())] = char(pick(256));
    return file;
}

static Bytes wavCase() {
    int16_t channels = 1 + pick(8), bits = 8 * (1 + pick(4));
    if (chance(10)) channels = -channels;
    int32_t rate = chance(5) ? 0 : 1 + pick(192000);
    int32_t size = chance(5) ? int32_t(rng()) : pick(100'000'000);
    Bytes file = "RIFF" + le(int32_t(rng())) + "WAVEfmt " + le(int32_t(16)) + le(int16_t(1)) +
                 le(channels) + le(rate) + le(int32_t(0)) + le(int16_t(0)) + le(bits) +
                 (chance(20) ? "LIST" : "data") + le(size) + noise(pick(64));
    if (chance(5)) file[pick(12)] = 'x';
    return file;
}

// GetLengthForLevel: Ogg, then WAV if that is non-negative.
static std::optional<float> songLength(fs::path const& file) {
    if (auto ogg = SongCore::Utils::GetLengthFromOggVorbis(file)) return *ogg;
    float wav = SongCore::Utils::GetLengthFromWavRiff(file);
    if (wav >= 0 && !std::isnan(wav)) return wav;
    return std::nullopt;
}

#ifdef __aarch64__
using SongCore::Utils::SHA1_NEON;
#endif

// PC SongCore's source/SongCore/Utilities/Hashing.cs (commit 6033363),
// transcribed: Info.dat, then every listed file that exists, in order.
static std::string pcHash(fs::path const& level, std::vector<std::string> const& files) {
    SHA1_NEON sha;
    // Windows finds Info.dat whatever its casing.
    sha.updateFile(level / (fs::is_regular_file(level / "Info.dat") ? "Info.dat" : "info.dat"));
    for (auto const& file : files)
        if (fs::is_regular_file(level / file)) sha.updateFile(level / file);
    return sha.finalize();
}

int main() {
    fs::path root = fs::temp_directory_path() / ("songcore-parity-" + std::to_string(std::random_device{}()));
    fs::create_directories(root);

    fs::path audioFile = root / "song";
    auto compareLength = [&](char const* what, int i) {
        auto a = songLength(audioFile);
        auto b = SongCoreRust::Utils::GetSongLength(audioFile);
        check(a.has_value() == b.has_value() && (!a || sameFloat(*a, *b)), what, i);
        outcomes[std::string(what) + (a ? " length" : " rejected")]++;
    };
    for (int i = 0; i < 4000; i++) {
        write(audioFile, oggCase());
        compareLength("ogg", i);
    }

    for (int i = 0; i < 2000; i++) {
        Bytes wav = wavCase();
#ifdef __aarch64__
        // Zero block sizes trap on x86, so only the AArch64 run covers them.
        if (chance(5)) wav.replace(34, 2, le(int16_t(pick(8))));
#endif
        write(audioFile, wav);
        compareLength("wav", i);
    }

    for (int i = 0; i < 1500; i++) {
        fs::path level = root / std::to_string(i);
        fs::create_directories(level / "folder");
        auto file = [&](std::string const& name, int percent) {
            if (chance(percent)) write(level / name, noise(pick(chance(5) ? 200000 : 300)));
        };
        bool intact = chance(50);
        file("info.dat", intact ? 0 : 30);
        file("Info.dat", intact ? 100 : 85);
        file("song.ogg", intact ? 100 : 85);

        std::vector<std::string> names = {"", "folder", "missing.dat"};
        for (int n = 0; n < 6; n++) {
            names.push_back("map" + std::to_string(n) + ".dat");
            file(names.back(), intact ? 100 : 80);
        }
        auto name = [&] {
            if (intact) return StringW{names[3 + pick(6)]};
            return StringW{chance(8) ? std::nullopt : std::optional(names[pick(names.size())])};
        };

        using V2 = SongCore::CustomJSONData::CustomLevelInfoSaveDataV2;
        using V4 = SongCore::CustomJSONData::CustomBeatmapLevelSaveDataV4;

        std::vector<V2::Beatmap> beatmaps(pick(5));
        for (auto& b : beatmaps) b.beatmapFilename = name();
        V2::Set set;
        for (auto& b : beatmaps) set.difficultyBeatmaps.push_back(&b);
        V2 v2;
        v2.difficultyBeatmapSets.push_back(&set);
        if (chance(20)) v2.difficultyBeatmapSets.push_back(nullptr);
        if (chance(20)) v2.difficultyBeatmapSets.push_back(&set);

        std::vector<V4::Beatmap> difficulties(pick(5));
        V4 v4;
        v4.audio.audioDataFilename = intact || chance(75) ? StringW{"song.ogg"} : name();
        for (auto& d : difficulties) {
            d = {name(), name()};
            v4.difficultyBeatmaps.push_back(&d);
        }
        if (chance(20)) v4.difficultyBeatmaps.push_back(nullptr);

        auto a2 = SongCore::Utils::GetCustomLevelHash(level, &v2);
        auto b2 = SongCoreRust::Utils::GetCustomLevelHash(level, reinterpret_cast<SongCoreRust::CustomJSONData::CustomLevelInfoSaveDataV2*>(&v2));
        check(a2 == b2, "hash v2", i);
        auto a4 = SongCore::Utils::GetCustomLevelHash(level, &v4);
        auto b4 = SongCoreRust::Utils::GetCustomLevelHash(level, reinterpret_cast<SongCoreRust::CustomJSONData::CustomBeatmapLevelSaveDataV4*>(&v4));
        check(a4 == b4, "hash v4", i);
        // Against PC, for the levels Quest loads: BasicVerifyMap requires every
        // referenced file. Windows cannot hold both Info.dat casings.
        bool lower = fs::is_regular_file(level / "info.dat");
        bool upper = fs::is_regular_file(level / "Info.dat");
        if (lower != upper) {
            auto present = [&](std::string const& f) { return fs::is_regular_file(level / f); };

            std::vector<std::string> files2;
            bool complete2 = true;
            for (auto* s : v2.difficultyBeatmapSets) {
                if (!s) continue;
                for (auto* b : s->difficultyBeatmaps) {
                    files2.push_back(std::string(b->beatmapFilename));
                    complete2 &= present(files2.back());
                }
            }
            if (complete2) {
                check(a2 == pcHash(level, files2), "hash v2 against PC", i);
                outcomes["v2 matched PC"]++;
            }

            std::vector<std::string> files4{std::string(v4.audio.audioDataFilename)};
            bool complete4 = present(files4[0]);
            for (auto* d : v4.difficultyBeatmaps) {
                if (!d) continue;
                auto beatmap = std::string(d->beatmapDataFilename);
                auto lightshow = std::string(d->lightshowDataFilename);
                complete4 &= present(beatmap) && (lightshow.empty() || present(lightshow));
                files4.push_back(beatmap);
                files4.push_back(lightshow);
            }
            if (complete4) {
                check(a4 == pcHash(level, files4), "hash v4 against PC", i);
                outcomes["v4 matched PC"]++;
            }
        }
        outcomes[a2 ? "v2 hash" : "v2 none"]++;
        outcomes[a4 ? "v4 hash" : "v4 none"]++;
    }

    fs::remove_all(root);
    for (auto const& [what, count] : outcomes) std::printf("  %-20s %d\n", what.c_str(), count);
    std::printf("%d mismatches\n", failures);
    return failures != 0;
}
