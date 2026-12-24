// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//
// Ableton Link, as few plain functions as the DAW needs of it (together.rs).

#include <ableton/Link.hpp>
#include <chrono>

using Link = ableton::Link;
using us = std::chrono::microseconds;

extern "C" {

void *prismo_link_new(double bpm) {
  try {
    return new Link(bpm);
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
}
