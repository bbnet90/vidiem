// vidiem-listen: finds the spoken words in a sound, on this computer only.
//
//   vidiem-listen MODEL VOICE_MODEL LANGUAGE|auto [cpu]  < sound (mono, 16000 Hz, 32 bit float)
//   vidiem-listen --parts VOICE_MODEL  < sound: only where somebody speaks, for another recogniser
//
// One JSON line for every part: {"done":0.25,"language":"tr","words":[[start,end,sure,"word"],...]}
// and {"end":true} at the end. It is a program of its own, so that a failing graphics driver
// can never take ViDiem down with it. The recognition itself is done by whisper.cpp.
#include "whisper.h"
#include "ggml-backend.h"
#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <deque>
#include <functional>
#include <set>
#include <string>
#include <thread>
#include <vector>

static const int RATE = WHISPER_SAMPLE_RATE;
struct Span { double from, to; bool sure = true; };
struct Heard { double from, to; float sure; std::string text; };

static std::string quoted(const std::string & s) {
    std::string o = "\"";
    char b[8];
    for (size_t i = 0; i < s.size(); i++) {
        const unsigned char c = s[i];
        if (c >= 0x80) {
            // Half a letter would make the whole line unreadable
            const size_t more = c >= 0xF0 && c < 0xF5 ? 3 : c >= 0xE0 && c < 0xF0 ? 2 : c >= 0xC2 && c < 0xE0 ? 1 : 0;
            size_t k = 0;
            while (k < more && i + k + 1 < s.size() && ((unsigned char) s[i + k + 1] & 0xC0) == 0x80) k++;
            if (more && k == more) { o += s.substr(i, more + 1); i += more; }
        }
        else if (c == '"' || c == '\\') { o += '\\'; o += (char) c; }
        else if (c < 0x20) { snprintf(b, sizeof b, "\\u%04x", c); o += b; }
        else o += (char) c;
    }
    return o + "\"";
}
static void quiet(ggml_log_level level, const char * text, void *) { if (level == GGML_LOG_LEVEL_ERROR) fputs(text, stderr); }
static int fail(const char * why) { fprintf(stderr, "vidiem-listen: %s\n", why); return 1; }

// Parts in which somebody speaks. Without this, silence and music are "heard" as invented sentences.
static bool speech(const char * model, const std::vector<float> & sound, int threads, std::vector<Span> & out) {
    // The loudest value of every 10 ms, and of the 3 seconds around it
    const int STEP = RATE / 100, AROUND = 150;
    const int count = (int) (sound.size() / STEP);
    std::vector<float> loud(count, 0.0f), level(count, 0.0f);
    for (int i = 0; i < count; i++) for (int k = 0; k < STEP; k++) loud[i] = std::max(loud[i], std::fabs(sound[(size_t) i * STEP + k]));
    std::deque<int> best;
    for (int i = 0, next = 0; i < count; i++) {
        for (; next < count && next <= i + AROUND; next++) { while (!best.empty() && loud[best.back()] <= loud[next]) best.pop_back(); best.push_back(next); }
        while (best.front() < i - AROUND) best.pop_front();
        level[i] = loud[best.front()];
    }
    // Quiet voices are missed, so everything gets a similar loudness first
    std::vector<float> even(sound);
    for (size_t i = 0; i < even.size(); i++) even[i] *= std::min(0.7f / std::max(level[std::min((int) (i / STEP), count - 1)], 1e-4f), 20.0f);

    auto cp = whisper_vad_default_context_params();
    cp.n_threads = std::min(threads, 2); cp.use_gpu = false;
    auto * v = whisper_vad_init_from_file_with_params(model, cp);
    if (!v) return false;
    auto p = whisper_vad_default_params();
    p.threshold = 0.3f; p.min_speech_duration_ms = 120; p.min_silence_duration_ms = 160; p.speech_pad_ms = 60; p.max_speech_duration_s = 24.0f;
    auto * s = whisper_vad_segments_from_samples(v, p, even.data(), (int) even.size());
    if (s) {
        // After a pause the first seconds can be missed: go back as long as there is sound, with short breaks
        auto on = [&](int i) { return loud[i] > 0.0006f && loud[i] > level[i] * 0.03f; };
        for (int i = 0; i < whisper_vad_segments_n_segments(s); i++) {
            int a = std::clamp((int) whisper_vad_segments_get_segment_t0(s, i), 0, count - 1), b = std::clamp((int) whisper_vad_segments_get_segment_t1(s, i), a, count);
            const int before = out.empty() ? 0 : (int) std::lround(out.back().to * 100);
            for (int k = a, still = 0; k > std::max(before, a - 400) && still < 35; k--) if (on(k - 1)) { still = 0; a = k - 1; } else still++;
            for (int k = b, end = std::min(count, b + 60), still = 0; k < end && still < 15; k++) if (on(k)) { still = 0; b = k + 1; } else still++;
            if (!out.empty() && a <= before + 5 && b / 100.0 - out.back().from < 27.0) out.back().to = std::max(out.back().to, b / 100.0);
            else if (b > std::max(a, before)) out.push_back({ std::max(a, before) / 100.0, b / 100.0 });
        }
        // Music hides voices from this model. What it left out but can be heard is looked at as well, with more doubt.
        std::vector<Span> all;
        auto doubt = [&](int a, int b) {
            for (int i = a; i < b;) {
                while (i < b && !on(i)) i++;
                int e = i;
                for (int k = i, still = 0; k < b && still < 35; k++) if (on(k)) { still = 0; e = k + 1; } else still++;
                const int next = std::max(e, i + 1);
                while (e - i > 2400) {
                    // Too long for one look: cut at the quietest fifth of a second
                    int cut = i + 2400; float least = 1e9f;
                    for (int k = i + 1200; k < std::min(i + 2400, count - 9); k++) { float x = 0; for (int j = -10; j < 10; j++) x += loud[k + j]; if (x < least) { least = x; cut = k; } }
                    all.push_back({ i / 100.0, cut / 100.0, false }); i = cut;
                }
                if (e - i >= 40) all.push_back({ i / 100.0, e / 100.0, false });
                i = next;
            }
        };
        int last = 0;
        for (auto & x : out) { doubt(last, (int) std::lround(x.from * 100)); all.push_back(x); last = (int) std::lround(x.to * 100); }
        doubt(last, count);
        out = all;
        whisper_vad_free_segments(s);
    }
    whisper_vad_free(v);
    return s != nullptr;
}

// Sentences that the model learned from film subtitles and "hears" where nobody speaks
static bool invented(const std::string & t) {
    for (const char * x : { "Altyazı M.K", "Altyazı: M.K", "Amara.org", "Untertitelung des ZDF", "Sous-titrage Société Radio-Canada" }) if (t.find(x) != std::string::npos) return true;
    size_t a = t.find_first_not_of(" "), b = t.find_last_not_of(" .");
    if (a == std::string::npos || b == std::string::npos || b < a) return true;
    // [Music], (applause), ♪, and the same without brackets
    const std::string whole = t.substr(a, b - a + 1);
    for (const char * x : { "Music", "music", "Müzik", "müzik", "Musik", "Musique", "Música", "Applause", "Alkış" }) if (whole == x) return true;
    return (t[a] == '[' && t.find(']') == b) || (t[a] == '(' && t.find(')') == b) || whole == "♪" || whole == "♪♪" || whole == "♪ ♪";
}

// People do say this at the end of a video, but the model also "hears" it in music and noise
static bool goodbye(const std::string & t) {
    for (const char * x : { "zlediğiniz için teşekkür", "hanks for watching", "hank you for watching", "bone ol", "ubscribe" }) if (t.find(x) != std::string::npos) return true;
    return false;
}

int main(int n, char ** arg) {
    const bool only = n == 3 && !strcmp(arg[1], "--parts");
    if (n < 4 && !only) return fail("vidiem-listen MODEL VOICE_MODEL LANGUAGE|auto [cpu] < sound");
    whisper_log_set(quiet, nullptr);
    std::vector<float> sound;
    { std::vector<float> b(1 << 16); size_t k; while ((k = fread(b.data(), sizeof(float), b.size(), stdin)) > 0) sound.insert(sound.end(), b.begin(), b.begin() + k); }
    for (auto & x : sound) if (!std::isfinite(x)) x = 0;
    const double length = (double) sound.size() / RATE;
    const int threads = std::clamp((int) std::thread::hardware_concurrency() / 2, 1, 8);

    std::vector<Span> said;
    if (length >= 0.1 && !speech(arg[2], sound, threads, said)) return fail("the file for finding voices cannot be read");
    // Neighbouring parts together, as long as they fit into the 30 seconds that the model sees at once
    std::vector<std::vector<Span>> parts;
    for (auto & s : said) {
        if (parts.empty() || s.to - parts.back().front().from > 28.0 || s.from - parts.back().back().to > 4.0) parts.push_back({});
        parts.back().push_back(s);
    }
    if (only) {
        std::string o = "{\"parts\":[";
        char b[80];
        for (size_t i = 0; i < parts.size(); i++) {
            o += i ? ",[" : "[";
            for (size_t k = 0; k < parts[i].size(); k++) { snprintf(b, sizeof b, "%s[%.2f,%.2f,%s]", k ? "," : "", parts[i][k].from, parts[i][k].to, parts[i][k].sure ? "true" : "false"); o += b; }
            o += "]";
        }
        puts((o + "]}").c_str());
        return 0;
    }
    if (parts.empty()) { puts("{\"end\":true}"); return 0; }

    auto cp = whisper_context_default_params();
    // Only with a real graphics card: one that is part of the processor was slower than the processor itself
    cp.use_gpu = !(n > 4 && !strcmp(arg[4], "cpu")) && ggml_backend_dev_by_type(GGML_BACKEND_DEVICE_TYPE_GPU);
    cp.flash_attn = false; // The exact times of the words need the slower way
    cp.dtw_token_timestamps = true;
    // The layers that know the times differ from model to model
    const char * file = strrchr(arg[1], '/');
    cp.dtw_aheads_preset = strstr(file ? file : arg[1], "small") ? WHISPER_AHEADS_SMALL : WHISPER_AHEADS_LARGE_V3_TURBO;
    auto * w = whisper_init_from_file_with_params(arg[1], cp);
    if (!w) return fail("the speech model cannot be read");

    std::string language = arg[3];
    if (language != "auto" && whisper_lang_id(language.c_str()) < 0) return fail("unknown language");
    if (language == "auto") {
        // The longest part decides for the whole film
        auto & l = *std::max_element(parts.begin(), parts.end(), [](auto & a, auto & b) { return a.back().to - a.front().from < b.back().to - b.front().from; });
        size_t a = (size_t) (l.front().from * RATE), b = std::min(sound.size(), (size_t) (l.back().to * RATE));
        int id = whisper_pcm_to_mel(w, sound.data() + a, (int) (b - a), threads) ? -1 : whisper_lang_auto_detect(w, 0, threads, nullptr);
        language = id >= 0 ? whisper_lang_str(id) : "en";
    }
    const bool spaces = language != "ja" && language != "zh" && language != "th" && language != "yue" && language != "lo" && language != "my" && language != "km";

    // The words of one part. `look`: how often this sound was heard already
    std::function<bool(const std::vector<Span> &, int, std::vector<Heard> &)> hear = [&](const std::vector<Span> & part, int look, std::vector<Heard> & words) {
        const double from = std::max(0.0, part.front().from - 0.1), to = std::min(length, part.back().to + 0.1);
        std::vector<float> piece(sound.begin() + (size_t) (from * RATE), sound.begin() + std::min(sound.size(), (size_t) (to * RATE)));
        // The model refuses less than a second
        if (piece.size() < (size_t) RATE * 11 / 10) piece.resize(RATE * 11 / 10, 0.0f);
        auto p = whisper_full_default_params(WHISPER_SAMPLING_BEAM_SEARCH);
        p.beam_search.beam_size = 5;
        p.n_threads = threads; p.language = language.c_str();
        p.no_context = true; p.suppress_nst = true;
        p.print_progress = p.print_realtime = p.print_timestamps = p.print_special = false;
        if (whisper_full(w, p, piece.data(), (int) piece.size())) return false;

        for (int s = 0; s < whisper_full_n_segments(w); s++) {
            if (invented(whisper_full_get_segment_text(w, s))) continue;
            // Nobody says ten words in half a second: from the last word before to the first one after there must be time
            {
                double first = -1, last = -1, after = to; int c = 0;
                for (int k = 0; k < whisper_full_n_tokens(w, s); k++) {
                    auto d = whisper_full_get_token_data(w, s, k);
                    if (d.id >= whisper_token_eot(w)) continue;
                    c++;
                    if (d.t_dtw >= 0) { if (first < 0) first = from + d.t_dtw / 100.0; last = from + d.t_dtw / 100.0; }
                }
                for (int q = s + 1, found = 0; q < whisper_full_n_segments(w) && !found; q++) for (int k = 0; k < whisper_full_n_tokens(w, q) && !found; k++) {
                    auto d = whisper_full_get_token_data(w, q, k);
                    if (d.id < whisper_token_eot(w) && d.t_dtw >= 0) { after = from + d.t_dtw / 100.0; found = 1; }
                }
                const std::string t = whisper_full_get_segment_text(w, s);
                int letters = 0;
                for (unsigned char x : t) letters += (x & 0xC0) != 0x80;
                const double before = words.empty() ? part.front().from : words.back().from;
                if (letters > 20 && letters > 40 * std::max(0.0, after - before)) continue;
                // Invented sentences have all their words at one moment
                if (first >= 0 && c > 3 && last - first < 0.03 * c && (look || goodbye(t))) continue;
            }
            // Where no voice was found, only what the model is sure about
            {
                double at = -1, p = 0; int c = 0, doubtful = 0;
                std::set<int> different;
                for (int k = 0; k < whisper_full_n_tokens(w, s); k++) {
                    auto d = whisper_full_get_token_data(w, s, k);
                    if (d.id >= whisper_token_eot(w)) continue;
                    if (d.t_dtw >= 0) at = from + d.t_dtw / 100.0;
                    p += d.p; c++; different.insert(d.id);
                    bool sure = false;
                    for (auto & g : part) sure |= g.sure && at >= g.from - 0.3 && at <= g.to + 0.3;
                    doubtful += !sure;
                }
                // "Thank you.", "Oh, oh, oh": what it hears in music
                if (c && (look || doubtful * 2 > c) && (p / c < 0.6 || different.size() < 5 || goodbye(whisper_full_get_segment_text(w, s)) || whisper_full_get_segment_no_speech_prob(w, s) > 0.6f)) continue;
            }
            bool first = true;
            for (int k = 0; k < whisper_full_n_tokens(w, s); k++) {
                auto d = whisper_full_get_token_data(w, s, k);
                if (d.id >= whisper_token_eot(w)) continue;
                std::string t = whisper_full_get_token_text(w, s, k);
                const double at = from + (d.t_dtw >= 0 ? d.t_dtw : whisper_full_get_segment_t0(w, s)) / 100.0;
                // Letters can be cut in the middle, so a word goes on until the next space
                const bool letter = !t.empty() && ((unsigned char) t[0] & 0xC0) != 0x80;
                if (first || (spaces ? !t.empty() && t[0] == ' ' : letter)) words.push_back({ at, at, d.p, t });
                else { words.back().text += t; words.back().sure = std::min(words.back().sure, d.p); }
                first = false;
            }
        }
        // A word ends where the next one begins, but never goes on in silence
        for (size_t k = 0; k < words.size(); k++) {
            auto & x = words[k];
            if (k) x.from = std::max(x.from, words[k - 1].from);
            x.from = std::clamp(x.from, part.front().from, part.back().to);
            for (size_t g = 1; g < part.size(); g++) if (x.from > part[g - 1].to - 0.08 && x.from < part[g].from) x.from = part[g].from;
        }
        for (size_t k = 0; k < words.size(); k++) {
            auto & x = words[k];
            x.to = k + 1 < words.size() ? words[k + 1].from : part.back().to;
            for (auto & g : part) if (x.from >= g.from - 0.01 && x.from < g.to) x.to = std::min(x.to, g.to);
            x.to = std::max(x.to, x.from + 0.04);
        }
        // With music it sometimes stops in the middle and leaves out whole sentences: listen to those places again
        if (look >= 2) return true;
        std::vector<std::vector<Span>> left;
        for (size_t k = 0; k <= words.size(); k++) {
            const double a = k ? std::min(words[k - 1].to, words[k - 1].from + 0.8) : part.front().from, b = k < words.size() ? words[k].from : part.back().to;
            std::vector<Span> g; double sum = 0;
            for (auto & x : part) if (std::min(b, x.to) - std::max(a, x.from) > 0.2) { g.push_back({ std::max(a, x.from), std::min(b, x.to), x.sure }); sum += g.back().to - g.back().from; }
            if (sum > 1.5 && g.back().to - g.front().from < (part.back().to - part.front().from) * 0.9) left.push_back(g);
        }
        for (auto & g : left) {
            std::vector<Heard> more;
            if (!hear(g, look + 1, more)) return false;
            words.insert(words.end(), more.begin(), more.end());
        }
        std::stable_sort(words.begin(), words.end(), [](auto & a, auto & b) { return a.from < b.from; });
        for (size_t k = 0; k + 1 < words.size(); k++) words[k].to = std::max(words[k].from + 0.01, std::min(words[k].to, words[k + 1].from));
        return true;
    };
    for (size_t i = 0; i < parts.size(); i++) {
        std::vector<Heard> words;
        if (!hear(parts[i], 0, words)) return fail("the recognition stopped");
        std::string line = "{\"done\":" + std::to_string((double) (i + 1) / parts.size()) + ",\"language\":" + quoted(language) + ",\"words\":[";
        char b[96];
        for (size_t k = 0; k < words.size(); k++) {
            snprintf(b, sizeof b, "%s[%.2f,%.2f,%.3f,", k ? "," : "", words[k].from, words[k].to, words[k].sure);
            line += b + quoted(words[k].text) + "]";
        }
        puts((line + "]}").c_str());
        if (fflush(stdout)) return 1; // Nobody listens any more
    }
    puts("{\"end\":true}");
    whisper_free(w);
    return 0;
}
