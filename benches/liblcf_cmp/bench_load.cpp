#include "lcf/ldb/reader.h"
#include "lcf/lmu/reader.h"

#include <algorithm>
#include <cctype>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <numeric>
#include <print>
#include <sstream>
#include <string>
#include <vector>

namespace fs = std::filesystem;
using clock_type = std::chrono::steady_clock;

namespace {

auto read_file(const fs::path& path) -> std::string {
    std::ifstream const f(path, std::ios::binary);
    if (!f) {
        std::cerr << "could not open " << path << "\n";
        std::exit(1);
    }
    std::ostringstream ss;
    ss << f.rdbuf();
    return ss.str();
}

struct Stats {
    double min_ms, mean_ms, median_ms, max_ms, stddev_ms;
};

auto summarize(std::vector<double>& samples_ms) -> Stats {
    std::sort(samples_ms.begin(), samples_ms.end());
    double const sum = std::accumulate(samples_ms.begin(), samples_ms.end(), 0.0);
    double const mean = sum / static_cast<double>(samples_ms.size());
    double sq_sum = 0.0;
    for (double const v : samples_ms) {
        sq_sum += (v - mean) * (v - mean);
}
    double const stddev = std::sqrt(sq_sum / static_cast<double>(samples_ms.size()));
    double const median = samples_ms[samples_ms.size() / 2];
    return Stats{ .min_ms=samples_ms.front(), .mean_ms=mean, .median_ms=median, .max_ms=samples_ms.back(), .stddev_ms=stddev };
}

void print_stats(const char* label, const Stats& s, size_t iters) {
    std::println(
        "{:24} iters={:<6} min={:.4f}ms mean={:.4f}ms median={:.4f}ms max={:.4f}ms stddev={:.4f}ms",
        label,
        iters,
        s.min_ms,
        s.mean_ms,
        s.median_ms,
        s.max_ms,
        s.stddev_ms
    );
}

constexpr int WARMUP = 20;
constexpr int ITERS = 300;

void bench_ldb(const fs::path& path) {
    std::string const bytes = read_file(path);

    for (int i = 0; i < WARMUP; i++) {
        std::istringstream iss(bytes);
        auto const db = lcf::LDB_Reader::Load(iss, "");
        if (!db) {
            std::cerr << "warmup load failed\n";
            std::exit(1);
        }
    }

    std::vector<double> samples;
    samples.reserve(ITERS);
    for (int i = 0; i < ITERS; i++) {
        auto const t0 = clock_type::now();
        {
            std::istringstream iss(bytes);
            auto const db = lcf::LDB_Reader::Load(iss, "");
            if (!db) {
                std::cerr << "load failed\n";
                std::exit(1);
            }
        }
        auto const t1 = clock_type::now();
        samples.push_back(std::chrono::duration<double, std::milli>(t1 - t0).count());
    }

    print_stats("ldb (single database)", summarize(samples), ITERS);
}

void bench_maps(const fs::path& dir) {
    std::vector<std::string> map_bytes;
    for (const auto& entry : fs::directory_iterator(dir)) {
        // Case-insensitive, as the Rust benchmark is: both must time the same files.
        std::string ext = entry.path().extension().string();
        std::transform(ext.begin(), ext.end(), ext.begin(), [](unsigned char c) -> char {
            return static_cast<char>(std::tolower(c));
        });
        if (ext == ".lmu") {
            map_bytes.push_back(read_file(entry.path()));
        }
    }
    if (map_bytes.empty()) {
        std::cerr << "no .lmu files found in " << dir << "\n";
        std::exit(1);
    }

    auto const load_all = [&] -> void {
        for (auto const& bytes : map_bytes) {
            std::istringstream iss(bytes);
            auto const map = lcf::LMU_Reader::Load(iss, "");
            if (!map) {
                std::cerr << "map load failed\n";
                std::exit(1);
            }
        }
    };

    for (int i = 0; i < (WARMUP / 4) + 1; i++) {
        load_all();
}

    constexpr int MAP_PASSES = 30;
    std::vector<double> samples;
    samples.reserve(MAP_PASSES);
    for (int i = 0; i < MAP_PASSES; i++) {
        auto const t0 = clock_type::now();
        load_all();
        auto const t1 = clock_type::now();
        samples.push_back(std::chrono::duration<double, std::milli>(t1 - t0).count());
    }

    std::println("({} map files per pass)", map_bytes.size());
    print_stats("maps (one full pass)", summarize(samples), MAP_PASSES);

    // Also report per-file average, for a number directly comparable to the ldb
    // line above.
    std::vector<double> per_file;
    per_file.reserve(samples.size());
    for (double const v : samples) {
        per_file.push_back(v / static_cast<double>(map_bytes.size()));
}
    print_stats("maps (per file)", summarize(per_file), MAP_PASSES);
}

}  // namespace

auto main(int argc, char* const* argv) -> int {
    if (argc < 3) {
        std::cerr << "usage: bench_load <ldb|maps> <path>\n";
        return 2;
    }
    std::string const mode = argv[1];
    fs::path const path = argv[2];

    if (mode == "ldb") {
        bench_ldb(path);
    } else if (mode == "maps") {
        bench_maps(path);
    } else {
        std::cerr << "unknown mode: " << mode << "\n";
        return 2;
    }
    return 0;
}
