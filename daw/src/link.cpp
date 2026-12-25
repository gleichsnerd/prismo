// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//
// Ableton Link, as few plain functions as the DAW needs of it (together.rs, network.rs).

#include <ableton/LinkAudio.hpp>
#include <algorithm>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <memory>
#include <string>

using Link = ableton::LinkAudio;
using Sink = ableton::LinkAudioSink;
using Source = ableton::LinkAudioSource;
using us = std::chrono::microseconds;

extern "C" {

void *prismo_link_new(double bpm, const char *name) {
  try {
    return new Link(bpm, name);
  } catch (...) {
    return nullptr;
  }
}
void prismo_link_free(void *l) { delete static_cast<Link *>(l); }
void prismo_link_on(void *l, bool on) { static_cast<Link *>(l)->enable(on); }
unsigned long long prismo_link_others(void *l) { return static_cast<Link *>(l)->numPeers(); }
long long prismo_link_now(void *l) { return static_cast<Link *>(l)->clock().micros().count(); }

// from the window's thread
double prismo_link_tempo(void *l) { return static_cast<Link *>(l)->captureAppSessionState().tempo(); }
void prismo_link_set_tempo(void *l, double bpm) {
  auto &link = *static_cast<Link *>(l);
  auto s = link.captureAppSessionState();
  s.setTempo(bpm, link.clock().micros());
  link.commitAppSessionState(s);
}

// from the audio thread: how fast it's going, and where in the bar it is at a moment
void prismo_link_at(void *l, long long t, double quantum, double *bpm, double *phase) {
  auto s = static_cast<Link *>(l)->captureAudioSessionState();
  *bpm = s.tempo();
  *phase = s.phaseAtTime(us(t), quantum);
}
// and to have it there then, if nobody else is
void prismo_link_be(void *l, double beat, long long t, double quantum) {
  auto &link = *static_cast<Link *>(l);
  auto s = link.captureAudioSessionState();
  s.requestBeatAtTime(beat, us(t), quantum);
  link.commitAudioSessionState(s);
}

// Sound. All but `send` from the window's thread.

void prismo_link_audio(void *l, bool on) { static_cast<Link *>(l)->enableLinkAudio(on); }

// What there is to hear, each its id (16 hex digits), its name and whose it is, with a unit
// separator between and a line each. How long that is, whether or not it fitted.
size_t prismo_link_channels(void *l, char *out, size_t most) {
  std::string all;
  try {
    for (const auto &c : static_cast<Link *>(l)->channels()) {
      char hex[3];
      for (const auto b : c.id) {
        std::snprintf(hex, sizeof hex, "%02x", static_cast<unsigned>(b));
        all += hex;
      }
      const auto plain = [&](const std::string &s) {
        for (const char x : s)
          all += static_cast<unsigned char>(x) < ' ' ? ' ' : x;
      };
      all += '\x1f';
      plain(c.name);
      all += '\x1f';
      plain(c.peerName);
      all += '\n';
    }
  } catch (...) {
    return 0;
  }
  std::memcpy(out, all.data(), std::min(most, all.size()));
  return all.size();
}

void *prismo_link_sink_new(void *l, const char *name, size_t samples) {
  try {
    return new Sink(*static_cast<Link *>(l), std::string(name), samples);
  } catch (...) {
    return nullptr;
  }
}
void prismo_link_sink_free(void *s) { delete static_cast<Sink *>(s); }
void prismo_link_sink_name(void *s, const char *name) {
  try {
    static_cast<Sink *>(s)->setName(name);
  } catch (...) {
  }
}

// from the audio thread: stereo frames that are heard from a moment on. Whether anybody listens.
bool prismo_link_send(void *l, void *s, const float *in, size_t frames, long long t, double quantum,
                      unsigned rate) {
  auto buffer = Sink::BufferHandle(*static_cast<Sink *>(s));
  if (!buffer || buffer.maxNumSamples < frames * 2)
    return false;
  for (size_t i = 0; i < frames * 2; i++) {
    const float x = in[i] * 32767.0f;
    // (not a number: nothing)
    buffer.samples[i] = x >= 32767.0f ? 32767 : x <= -32767.0f ? -32767 : x == x ? static_cast<int16_t>(x < 0 ? x - 0.5f : x + 0.5f) : 0;
  }
  const auto state = static_cast<Link *>(l)->captureAudioSessionState();
  return buffer.commit(state, state.beatAtTime(us(t), quantum), quantum, frames, 2, rate);
}

// What comes of a channel goes to `got`, on a thread of Link's: samples, how many to a frame,
// frames, their rate, and when the first is heard and when the last has been, by Link's clock.
// `done` is called once, when `got` never will be again.
void *prismo_link_source_new(void *l, const char *hex, void *to,
                             void (*got)(void *, const int16_t *, size_t, size_t, unsigned, double, double),
                             void (*done)(void *)) {
  const std::shared_ptr<void> kept(to, done);
  auto *link = static_cast<Link *>(l);
  try {
    ableton::ChannelId id;
    for (size_t i = 0; i < id.size(); i++)
      id[i] = static_cast<uint8_t>(std::stoi(std::string(hex + 2 * i, 2), nullptr, 16));
    return new Source(*link, id, [link, kept, got](Source::BufferHandle b) {
      const double quantum = 4.0;
      const auto state = link->captureAppSessionState();
      const auto from = b.info.beginBeats(state, quantum), to = b.info.endBeats(state, quantum);
      if (!from || !to || !b.info.sampleRate || !b.info.numChannels)
        return;
      const auto at = [&](double beat) {
        // (to better than the whole microseconds it answers in)
        const auto t = state.timeAtBeat(beat, quantum);
        return static_cast<double>(t.count()) + (beat - state.beatAtTime(t, quantum)) * 6e7 / state.tempo();
      };
      got(kept.get(), b.samples, b.info.numChannels, b.info.numFrames, b.info.sampleRate, at(*from), at(*to));
    });
  } catch (...) {
    return nullptr;
  }
}
void prismo_link_source_free(void *s) { delete static_cast<Source *>(s); }
}
