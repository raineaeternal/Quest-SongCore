#pragma once
// Host stand-in: SHA1_NEON only builds for AArch64 (see run.sh). This has the same interface on top of
// OpenSSL, including the uppercase output and updateFile's error handling.
#include <openssl/evp.h>
#include <cstdio>
#include <filesystem>
#include <fstream>
#include <string>
#include <vector>

struct SHA1_NEON {
    EVP_MD_CTX* context = EVP_MD_CTX_new();
    SHA1_NEON() { EVP_DigestInit_ex(context, EVP_sha1(), nullptr); }
    ~SHA1_NEON() { EVP_MD_CTX_free(context); }

    bool updateFile(std::filesystem::path const& path) {
        std::ifstream file(path, std::ios::binary);
        if (!file) return false;
        std::vector<char> chunk(64 * 1024);
        while (file) {
            file.read(chunk.data(), chunk.size());
            if (file.gcount() > 0) EVP_DigestUpdate(context, chunk.data(), file.gcount());
        }
        return file.eof();
    }

    std::string finalize() {
        unsigned char digest[20];
        EVP_DigestFinal_ex(context, digest, nullptr);
        char hex[41];
        for (int i = 0; i < 20; i++) std::snprintf(hex + i * 2, 3, "%02X", digest[i]);
        return hex;
    }
};
