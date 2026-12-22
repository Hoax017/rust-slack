import React from "react";
import { AbsoluteFill, Audio, Sequence, staticFile } from "remotion";
import { ColdStartScene } from "./scenes/ColdStartScene";
import { ShowcaseScene } from "./scenes/ShowcaseScene";
import { LiveDmScene } from "./scenes/LiveDmScene";
import { EndMetricsScene } from "./scenes/EndMetricsScene";

/**
 * Main 25.50s (1530 frames @ 60fps, True 4K 3840x2160) Launch Video:
 *   0.00s –  5.20s (0..312)    : Snappy side-by-side cold start (Slack vs Rust Slack — zero dead air)
 *   5.20s – 11.20s (312..672)  : Real live 120Hz scrolling + Canvas pane showcase
 *  11.20s – 18.00s (672..1080) : Live two-client typing & DM (Neevash & Deven)
 *  18.00s – 25.50s (1080..1530): Clean Before/After metrics end screen (~6.2s hold, zero footer clutter)
 */
export const FastSlackLaunch: React.FC = () => {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0a0b10" }}>
      <Audio src={staticFile("lyria_master.wav")} />

      <Sequence from={0} durationInFrames={312}>
        <ColdStartScene />
      </Sequence>

      <Sequence from={312} durationInFrames={360}>
        <ShowcaseScene />
      </Sequence>

      <Sequence from={672} durationInFrames={408}>
        <LiveDmScene />
      </Sequence>

      <Sequence from={1080} durationInFrames={450}>
        <EndMetricsScene />
      </Sequence>
    </AbsoluteFill>
  );
};
