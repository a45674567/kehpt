// Open Media List. Offline reader, planner and writer for Linux.
#include <algorithm>
#include <array>
#include <charconv>
#include <chrono>
#include <cstdint>
#include <ctime>
#include <filesystem>
#include <iostream>
#include <map>
#include <memory>
#include <set>
#include <stdexcept>
#include <string>
#include <string_view>
#include <tuple>
#include <vector>

#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>
#include <openssl/evp.h>
#include <openssl/rand.h>

namespace oml {
using std::string;
using std::string_view;
using std::vector;
using Strings = std::set<string>;
namespace fs = std::filesystem;

constexpr size_t byte_limit = 32 * 1024 * 1024;
constexpr size_t line_limit = 300000;
constexpr string_view latest = "Open Media List 0.5";

void check(bool ok, const char* why) {
    if (!ok) throw std::runtime_error(why);
}

string hex(const unsigned char* bytes, size_t length) {
    constexpr char digit[] = "0123456789abcdef";
    string result;
    for (size_t i = 0; i < length; ++i) {
        result.push_back(digit[bytes[i] >> 4]);
        result.push_back(digit[bytes[i] & 15]);
    }
    return result;
}

struct Sha256 {
    std::unique_ptr<EVP_MD_CTX, decltype(&EVP_MD_CTX_free)>
        ctx{EVP_MD_CTX_new(), EVP_MD_CTX_free};

    Sha256() {
        check(ctx && EVP_DigestInit_ex(ctx.get(), EVP_sha256(), nullptr) == 1,
              "SHA-256 unavailable");
    }
    void update(string_view chunk) {
        check(EVP_DigestUpdate(ctx.get(), chunk.data(), chunk.size()) == 1,
              "SHA-256 update failed");
    }
    string finish() {
        unsigned char bytes[32];
        check(EVP_DigestFinal_ex(ctx.get(), bytes, nullptr) == 1, "SHA-256 failed");
        return hex(bytes, sizeof bytes);
    }
};

string seal(string_view body) {
    Sha256 hash;
    hash.update(body);
    return "seal\t" + hash.finish() + "\n";
}

// Reject malformed sequences (including overlong encodings) before testing
// blankness. Keep the original bytes for serialization and comparisons.
void validate_text(string_view value) {
    bool visible = false;
    while (!value.empty()) {
        unsigned char lead = value.front();
        value.remove_prefix(1);
        check(lead < 128 || (lead >= 0xc2 && lead <= 0xf4), "bad UTF-8 lead");
        int count = lead < 128 ? 0 : lead < 0xe0 ? 1 : lead < 0xf0 ? 2 : 3;
        unsigned cp = lead & (0x7f >> (count ? count + 1 : 0));
        for (int j = 0; j < count; ++j) {
            check(!value.empty() && (value.front() & 0xc0) == 0x80, "bad UTF-8 continuation");
            cp = (cp << 6) | (value.front() & 63);
            value.remove_prefix(1);
        }
        constexpr unsigned minimum[] = {0, 128, 2048, 65536};
        check(cp >= minimum[count] && cp <= 0x10ffff && !(0xd800 <= cp && cp <= 0xdfff),
              "invalid UTF-8 scalar");
        check(cp >= 32 && cp != 127, "control character in value");
        if (!(cp == 32 || cp == 0x85 || cp == 0xa0 || cp == 0x1680 ||
              (0x2000 <= cp && cp <= 0x200a) || cp == 0x2028 || cp == 0x2029 ||
              cp == 0x202f || cp == 0x205f || cp == 0x3000 || cp == 0xfeff))
            visible = true;
    }
    check(visible, "blank field");
}

bool digit(char c) { return c >= '0' && c <= '9'; }
bool lower(char c) { return c >= 'a' && c <= 'z'; }
bool upper(char c) { return c >= 'A' && c <= 'Z'; }
bool alnum(char c) { return digit(c) || lower(c) || upper(c); }
bool hex_digit(char c) { return digit(c) || (c >= 'a' && c <= 'f'); }

bool uuid(string_view s) {
    if (s.size() != 45 || !s.starts_with("urn:uuid:")) return false;
    for (size_t i = 9; i < s.size(); ++i) {
        bool dash = i == 17 || i == 22 || i == 27 || i == 32;
        if (dash ? s[i] != '-' : !hex_digit(s[i])) return false;
    }
    return s[23] >= '1' && s[23] <= '8' && string_view("89ab").find(s[28]) != s.npos;
}

bool extension(string_view key) {
    if (!key.starts_with("x-")) return false;
    int dots = 0;
    bool part = false;
    for (char c : key.substr(2)) {
        if (c == '.' && part) {
            ++dots;
            part = false;
        } else if (lower(c) || digit(c) || c == '-') part = true;
        else return false;
    }
    return part && dots >= 2;
}

void timestamp(string_view s) {
    using namespace std::chrono;
    constexpr string_view pattern = "0000-00-00T00:00:00Z";
    check(s.size() == pattern.size(), "bad UTC timestamp length");
    for (size_t i = 0; i < s.size(); ++i)
        check(pattern[i] == '0' ? digit(s[i]) : s[i] == pattern[i], "bad UTC timestamp");
    auto pair = [&](size_t i) -> unsigned { return 10 * (s[i] - '0') + s[i+1] - '0'; };
    int y = 100 * pair(0) + pair(2);
    check(y && year_month_day{year{y}, month{pair(5)}, day{pair(8)}}.ok() &&
          pair(11) < 24 && pair(14) < 60 && pair(17) < 60, "invalid UTC date or time");
}

uint64_t byte_count(string_view s) {
    uint64_t n = 0;
    const char* end = s.data() + s.size();
    auto result = std::from_chars(s.data(), end, n);
    check(result.ec == std::errc{} && result.ptr == end && (s.size() == 1 || s[0] != '0'),
          "bad size");
    return n;
}

bool mime_part(string_view s) {
    if (s.empty() || !(lower(s.front()) || digit(s.front()))) return false;
    for (char c : s)
        if (!lower(c) && !digit(c) && string_view("!#$&^_.+-").find(c) == s.npos)
            return false;
    return true;
}

string folded(string s) {
    for (char& c : s) if (upper(c)) c += 'a' - 'A';
    return s;
}

void portable(string_view path) {
    check(path.size() <= 1024, "path/key over 1024 characters");
    while (true) {
        auto slash = path.find('/');
        auto segment = path.substr(0, slash);
        check(!segment.empty() && segment.size() <= 200 && segment.front() != '.' &&
              segment.back() != '.', "bad path/key segment");
        for (char c : segment)
            check(alnum(c) || c == '_' || c == '~' || c == '-' || c == '.', "bad path/key character");
        auto stem = folded(string(segment.substr(0, segment.find('.'))));
        check(stem != "con" && stem != "aux" && stem != "prn" && stem != "nul" &&
              !(stem.size() == 4 && (stem.starts_with("com") || stem.starts_with("lpt")) &&
                stem.back() >= '1' && stem.back() <= '9'), "reserved device name");
        if (slash == path.npos) return;
        path.remove_prefix(slash + 1);
    }
}

struct Fields {
    Strings required, optional, repeated;
};

const std::map<string, Fields> schema{
    {"project", {{"name","description","license","published","revision","recovery"}, {}, {"parent"}}},
    {"asset", {{"name"}, {}, {}}},
    {"file", {{"asset","name","path","mime","size","sha256","role"},
              {"sha512","sourcePath","coverage","discovery","method"},
              {"requires","alternative","derivedFrom","unresolved"}}},
    {"copy", {{"file","store","key"}, {"version","domain"}, {}}},
    {"event", {{"copy","at","outcome","agent"}, {}, {}}}
};

struct Record {
    string kind, id;
    vector<std::pair<string,string>> fields;
    std::map<string, Strings> index;

    Record(string type, string identity, vector<std::pair<string,string>> pairs = {})
        : kind(std::move(type)), id(std::move(identity)), fields(std::move(pairs)) {}

    void validate() {
        check(schema.contains(kind), "unknown record kind");
        const auto& rules = schema.at(kind);
        for (const auto& [key, value] : fields) {
            bool many = rules.repeated.contains(key);
            check(many || rules.required.contains(key) || rules.optional.contains(key) ||
                  extension(key), "unknown field");
            validate_text(value);
            auto& values = index[key];
            check((many || values.empty()) && values.insert(value).second, "duplicate field or list value");
        }
        for (const auto& key : rules.required) check(index.contains(key), "missing required field");
    }

    const Strings& all(const string& key) const {
        static const Strings empty;
        auto it = index.find(key);
        return it == index.end() ? empty : it->second;
    }
    bool has(const string& key) const { return index.contains(key); }
    const string& get(const string& key) const {
        static const string absent;
        const auto& values = all(key);
        return values.empty() ? absent : *values.begin();
    }
};

using Records = vector<Record>;

Records parse(string_view input) {
    check(input.size() <= byte_limit, "32 MiB manifest limit exceeded");
    check(input.size() >= 70, "missing seal");
    string_view body = input.substr(0, input.size() - 70);
    check(seal(body) == input.substr(body.size()), "seal mismatch or missing final LF");

    size_t lines = 0;
    auto line = [&]() {
        check(++lines <= line_limit, "300000 line limit exceeded");
        auto end = body.find('\n');
        check(end != body.npos, "missing line or LF");
        string_view part = body.substr(0, end);
        body.remove_prefix(end + 1);
        return part;
    };
    auto split = [](string_view row) -> std::pair<string,string> {
        auto tab = row.find('\t');
        check(tab != row.npos, "missing TAB delimiter");
        return {string(row.substr(0, tab)), string(row.substr(tab + 1))};
    };

    auto header = line();
    check(header == latest || header == "Open Media List 0.4" || header == "Open Media List 0.3",
          "unsupported header");
    Records records;
    while (!body.empty()) {
        auto [kind, id] = split(line());
        Record record(kind, id);
        for (auto row = line(); row != "end"; row = line())
            record.fields.push_back(split(row));
        check(uuid(id), "bad record ID");
        record.validate();
        records.push_back(std::move(record));
    }
    return records;
}

string serialize(const Records& records) {
    string body = string(latest) + "\n";
    for (const Record& r : records) {
        body += r.kind + "\t" + r.id + "\n";
        for (const auto& [key, value] : r.fields) body += key + "\t" + value + "\n";
        body += "end\n";
    }
    return body + seal(body);
}

void check_file(const Record& f) {
    const auto& mime = f.get("mime");
    auto slash = mime.find('/');
    check(slash != mime.npos && mime_part(string_view(mime).substr(0, slash)) &&
          mime_part(string_view(mime).substr(slash + 1)), "bad MIME type");
    byte_count(f.get("size"));
    for (auto key : {"sha256", "sha512"}) {
        if (!f.has(key)) continue;
        const auto& digest = f.get(key);
        check(digest.size() == (string_view(key) == "sha256" ? 64 : 128) &&
              std::all_of(digest.begin(), digest.end(), hex_digit), "bad file digest");
    }
    portable(f.get("path"));
    check(f.get("path").starts_with("data/"), "path outside data/");
    const auto& role = f.get("role");
    static const Strings roles{"original","proxy","preview","derivative","sidecar","edit","document"};
    check(roles.contains(role), "unknown file role");
    bool derived = role == "derivative" || role == "proxy" || role == "preview";
    check(derived == f.has("derivedFrom"), "role/lineage mismatch");

    if (role != "edit") {
        for (auto key : {"coverage","discovery","method","alternative"})
            check(!f.has(key), "edit field on non-edit");
        return;
    }
    const auto& coverage = f.get("coverage");
    if (coverage == "complete")
        check(f.has("requires") && !f.has("unresolved"), "unsupported complete claim");
    else if (coverage == "partial") check(f.has("unresolved"), "partial without a gap");
    else check(coverage == "unknown", "missing or unknown coverage");

    const auto& discovery = f.get("discovery");
    bool method = discovery == "scan" || discovery == "mixed";
    check(method || discovery == "manual" || discovery == "unspecified", "bad discovery");
    check(method == f.has("method"), "discovery/method mismatch");
}

void check_locator(const Record& c) {
    for (auto key : {"store", "domain"}) {
        if (!c.has(key)) continue;
        const auto& s = c.get(key);
        check(s.size() <= 63 && lower(s.front()), "bad store/domain");
        for (char ch : s) check(lower(ch) || digit(ch) || ch == '-', "bad store/domain");
    }
    const auto& version = c.get("version");
    check(version.size() <= 256, "version too long");
    for (char ch : version)
        check(alnum(ch) || string_view("._~+-").find(ch) != string_view::npos, "bad version");
    portable(c.get("key"));
}

// A validated document owns its records. The indices refer to immutable positions,
// so forward links and record order do not affect validation.
struct Document {
    Records records;
    std::map<string, size_t> by_id;
    Strings files, packaged;
    string project;

    const Record& lookup(const string& id, const string& kind) const {
        auto it = by_id.find(id);
        check(it != by_id.end() && records[it->second].kind == kind, "missing or mistyped link");
        return records[it->second];
    }

    explicit Document(string_view wire) : records(parse(wire)) {
        Strings assets;
        for (size_t i = 0; i < records.size(); ++i) {
            const Record& r = records[i];
            check(by_id.emplace(r.id, i).second, "duplicate ID");
            if (r.kind == "project") {
                check(project.empty(), "multiple projects");
                project = r.id;
            } else if (r.kind == "asset") assets.insert(r.id);
            else if (r.kind == "file") files.insert(r.id);
        }
        check(!project.empty() && !assets.empty(), "missing project or asset");
        const auto& p = lookup(project, "project");
        timestamp(p.get("published"));
        const auto& rev = p.get("revision");
        check(uuid(rev) && !by_id.contains(rev), "bad revision");
        for (const auto& parent : p.all("parent"))
            check(uuid(parent) && !by_id.contains(parent) && parent != rev, "bad parent");

        Strings paths;
        std::map<string, size_t> indegree;
        for (const auto& id : files) {
            const auto& f = lookup(id, "file");
            check_file(f);
            lookup(f.get("asset"), "asset");
            assets.erase(f.get("asset"));
            check(paths.insert(folded(f.get("path"))).second, "path collision");
            indegree.try_emplace(id, 0);
            for (auto key : {"requires", "derivedFrom", "alternative"}) {
                for (const auto& target : f.all(key)) {
                    lookup(target, "file");
                    check(target != id, "self-link");
                    if (string_view(key) == "alternative")
                        check(!f.all("requires").contains(target), "required alternative");
                    else ++indegree[target];
                }
            }
            if (f.get("role") == "proxy" || f.get("role") == "preview") {
                check(f.all("derivedFrom").size() == 1, "expected one source");
                const auto& source = lookup(f.get("derivedFrom"), "file");
                check(f.get("asset") == source.get("asset") &&
                      (source.get("role") == "original" || source.get("role") == "derivative"),
                      "bad proxy or preview source");
            }
        }
        check(assets.empty(), "empty asset");
        for (const auto& path : paths) {
            auto it = paths.lower_bound(path + "/");
            check(it == paths.end() || !it->starts_with(path + "/"), "file used as directory");
        }

        // Kahn's algorithm, counting parallel edges once per field on both passes.
        vector<string> ready;
        for (const auto& [id, n] : indegree) if (!n) ready.push_back(id);
        for (size_t i = 0; i < ready.size(); ++i) {
            const auto& f = lookup(ready[i], "file");
            for (auto key : {"requires", "derivedFrom"})
                for (const auto& target : f.all(key))
                    if (!--indegree.at(target)) ready.push_back(target);
        }
        check(ready.size() == files.size(), "cycle in requirements or lineage");

        using Locator = std::tuple<string,string,string>;
        using Claims = std::map<string,string>;
        std::map<Locator, Claims> claims;
        Strings no_copy = files;
        for (const Record& r : records) {
            if (r.kind == "copy") {
                const auto& f = lookup(r.get("file"), "file");
                no_copy.erase(f.id);
                check_locator(r);
                if (r.get("store") == "package")
                    check(!r.has("version") && f.get("path") == r.get("key") &&
                          packaged.insert(f.id).second, "invalid or duplicate package binding");
                auto& known = claims[{r.get("store"), r.get("key"), r.get("version")}];
                for (auto key : {"size", "sha256", "sha512"}) {
                    if (!f.has(key)) continue;
                    auto [it, added] = known.emplace(key, f.get(key));
                    check(added || it->second == f.get(key), "conflicting locator claims");
                }
            } else if (r.kind == "event") {
                lookup(r.get("copy"), "copy");
                timestamp(r.get("at"));
                check(r.get("at") <= p.get("published"), "event after publication");
                static const Strings outcomes{"verified","missing","mismatch","unreachable"};
                check(outcomes.contains(r.get("outcome")), "unknown event outcome");
            }
        }
        check(no_copy.empty(), "file without a copy");
    }
};

// Fewer than 300000 summands, each < 2^64. Both totals fit in 83 bits.
using Total = __uint128_t;
string decimal(Total value) {
    string text;
    do {
        text.push_back(static_cast<char>('0' + value % 10));
        value /= 10;
    } while (value);
    std::reverse(text.begin(), text.end());
    return text;
}

// Only validated strings can reach this encoder. C0 controls are already excluded.
string quote(string_view s) {
    string result = "\"";
    for (char c : s) {
        if (c == '"' || c == '\\') result.push_back('\\');
        result.push_back(c);
    }
    return result + '"';
}

template<typename Range>
string json_array(const Range& strings) {
    string out = "[";
    for (const auto& s : strings) {
        if (out.size() > 1) out += ',';
        out += quote(s);
    }
    return out + ']';
}

int plan(const Document& doc, const char* path) {
    Strings chosen;
    vector<string> work;
    for (const auto& id : doc.files) {
        if (!path || doc.lookup(id, "file").get("path") == path) {
            chosen.insert(id);
            work.push_back(id);
        }
    }
    check(!chosen.empty(), "selection is not a declared path");
    Total total = 0, external = 0;
    Strings gaps;
    std::map<string,string> edits;
    for (size_t i = 0; i < work.size(); ++i) {
        const auto& f = doc.lookup(work[i], "file");
        for (const auto& next : f.all("requires"))
            if (chosen.insert(next).second) work.push_back(next);
        auto n = byte_count(f.get("size"));
        total += n;
        if (!doc.packaged.contains(f.id)) external += n;
        for (const auto& label : f.all("unresolved")) gaps.insert(label);
        if (f.has("coverage") && f.get("coverage") != "complete")
            edits.emplace(f.get("path"), f.get("coverage"));
    }
    bool complete = gaps.empty() && edits.empty();
    std::cout << R"({"projectId":)" << quote(doc.project)
              << R"(,"revision":)" << quote(doc.lookup(doc.project, "project").get("revision"))
              << R"(,"totalBytes":)" << quote(decimal(total))
              << R"(,"externalBytes":)" << quote(decimal(external))
              << R"(,"selected":)" << json_array(chosen)
              << R"(,"declaredCoverageComplete":)" << (complete ? "true" : "false")
              << R"(,"unresolved":)" << json_array(gaps)
              << R"(,"incompleteEdits":[)";
    bool first = true;
    for (const auto& [name, coverage] : edits) {
        if (!first) std::cout << ',';
        first = false;
        std::cout << R"({"path":)" << quote(name) << R"(,"coverage":)" << quote(coverage) << '}';
    }
    std::cout << "]}\n" << std::flush;
    check(std::cout.good(), "plan output failed");
    return complete ? 0 : 2;
}

string fresh_id() {
    unsigned char bytes[16];
    check(RAND_bytes(bytes, sizeof bytes) == 1, "random ID generation failed");
    bytes[6] = (bytes[6] & 15) | 0x40;
    bytes[8] = (bytes[8] & 63) | 0x80;
    string s = hex(bytes, sizeof bytes);
    for (auto offset : {20,16,12,8}) s.insert(offset, "-");
    return "urn:uuid:" + s;
}

string utc_now() {
    auto now = std::time(nullptr);
    std::tm t{};
    char buffer[21];
    check(now != -1 && gmtime_r(&now, &t) &&
          std::strftime(buffer, sizeof buffer, "%Y-%m-%dT%H:%M:%SZ", &t) == 20, "clock unavailable");
    return buffer;
}

struct Descriptor {
    int fd;
    explicit Descriptor(int handle) : fd(handle) { check(fd >= 0, "cannot open file"); }
    Descriptor(const Descriptor&) = delete;
    Descriptor& operator=(const Descriptor&) = delete;
    ~Descriptor() { if (fd >= 0) ::close(fd); }
};

// Only the paths explicitly supplied on the command line are opened.
template<typename Consumer>
uint64_t consume(const fs::path& path, Consumer accept) {
    Descriptor file(::open(path.c_str(), O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC));
    struct stat before{}, after{};
    check(fstat(file.fd, &before) == 0 && S_ISREG(before.st_mode), "expected a regular file");
    std::array<char, 65536> chunk;
    uint64_t size = 0;
    for (;;) {
        auto n = ::read(file.fd, chunk.data(), chunk.size());
        if (n < 0 && errno == EINTR) continue;
        check(n >= 0, "file read failed");
        if (n == 0) break;
        size += n;
        accept(string_view(chunk.data(), n));
    }
    check(fstat(file.fd, &after) == 0 && before.st_size == after.st_size &&
          size == static_cast<uint64_t>(after.st_size) &&
          before.st_mtim.tv_sec == after.st_mtim.tv_sec &&
          before.st_mtim.tv_nsec == after.st_mtim.tv_nsec &&
          before.st_ctim.tv_sec == after.st_ctim.tv_sec &&
          before.st_ctim.tv_nsec == after.st_ctim.tv_nsec, "input changed during read");
    return size;
}

Document load(const fs::path& path) {
    string wire;
    consume(path, [&](string_view chunk) {
        check(wire.size() + chunk.size() <= byte_limit, "32 MiB manifest limit exceeded");
        wire += chunk;
    });
    return Document(wire);
}

Records inventory(const fs::path& path) {
    auto name = path.filename().string();
    portable(name);
    Sha256 hash;
    auto size = consume(path, [&](string_view chunk) { hash.update(chunk); });
    auto asset = fresh_id(), file = fresh_id();
    return {
        {"project", fresh_id(), {
            {"name", name}, {"description", "Single-file inventory"},
            {"license", "No usage rights granted by this inventory."},
            {"published", utc_now()}, {"revision", fresh_id()},
            {"recovery", "Obtain authorisation separately and map shelf to the source directory."}
        }},
        {"asset", asset, {{"name", name}}},
        {"file", file, {
            {"asset", asset}, {"name", name}, {"path", "data/" + name},
            {"mime", "application/octet-stream"}, {"size", std::to_string(size)},
            {"sha256", hash.finish()}, {"role", "original"}
        }},
        {"copy", fresh_id(), {{"file", file}, {"store", "shelf"}, {"key", name}}}
    };
}

void publish(const Records& records, const fs::path& path) {
    string wire = serialize(records);
    Document checked(wire);
    check(checked.records.size() == records.size(), "record count changed");
    for (size_t i = 0; i < records.size(); ++i) {
        const auto& a = records[i];
        const auto& b = checked.records[i];
        check(a.kind == b.kind && a.id == b.id && a.fields == b.fields, "record changed");
    }

    Descriptor out(::open(path.c_str(), O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0600));
    try {
        string_view rest = wire;
        while (!rest.empty()) {
            auto n = ::write(out.fd, rest.data(), rest.size());
            if (n < 0 && errno == EINTR) continue;
            check(n > 0, "manifest write failed");
            rest.remove_prefix(n);
        }
        check(fsync(out.fd) == 0, "manifest sync failed");
        int status = ::close(out.fd);
        out.fd = -1;
        check(status == 0, "manifest close failed");
    } catch (...) {
        ::unlink(path.c_str());
        throw;
    }
}

fs::path directory(const fs::path& path) {
    return path.has_parent_path() ? path.parent_path() : fs::path(".");
}

int run(int argc, char** argv) {
    string_view action = argc > 1 ? argv[1] : "";
    if (action == "plan" && (argc == 3 || argc == 4))
        return plan(load(argv[2]), argc == 4 ? argv[3] : nullptr);
    if (action == "rewrite" && argc == 4) {
        auto doc = load(argv[2]);
        check(doc.packaged.empty() || fs::equivalent(directory(argv[2]), directory(argv[3])),
              "keep a list with package copies in the same directory");
        publish(doc.records, argv[3]);
        return 0;
    }
    if (action == "create" && argc == 4) {
        publish(inventory(argv[2]), argv[3]);
        return 0;
    }
    throw std::runtime_error("usage: oml-cpp plan INPUT.ml [data/path] | rewrite INPUT.ml NEW.ml | create SOURCE NEW.ml");
}
} // namespace oml

int main(int argc, char** argv) {
    try {
        return oml::run(argc, argv);
    } catch (const std::bad_alloc&) {
        std::cerr << "oml-cpp: memory exhausted, no validity determination\n";
    } catch (const std::exception& error) {
        std::cerr << "oml-cpp: " << error.what() << '\n';
    }
    return 1;
}
