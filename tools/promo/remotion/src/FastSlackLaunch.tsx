import React from "react";
import { AbsoluteFill, Audio, Sequence, staticFile } from "remotion";
import { ColdStartScene } from "./scenes/ColdStartScene";
import { ShowcaseScene } from "./scenes/ShowcaseScene";
import { LiveDmScene } from "./scenes/LiveDmScene";
import { EndMetricsScene } from "./scenes/EndMetricsScene";

/**
 * Main 28.50s (1710 frames @ 60fps) Launch Video Composition:
 *   0.00s –  8.50s (0..510)    : Side-by-side cold start (Slack vs fast_slack)
 *   8.50s – 13.50s (510..810)  : Full uncropped desktop showcase of fast_slack
 *  13.50s – 20.00s (810..1200) : Live side-by-side two-client chat (Neevash & Deven)
 *  20.00s – 28.50s (1200..1710): Clean Before/After metrics end screen (~6.6s hold)
 */
export const FastSlackLaunch: React.FC = () => {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0a0b10" }}>
      <Audio src={staticFile("lyria_master.wav")} />

      <Sequence from={0} durationInFrames={510}>
        <ColdStartScene />
      </Sequence>

      <Sequence from={510} durationInFrames={300}>
        <ShowcaseScene />
      </Sequence>

      <Sequence from={810} durationInFrames={390}>
        <LiveDmScene />
      </Sequence>

      <Sequence from={1200} durationInFrames={510}>
        <EndMetricsScene />
      </Sequence>
    </AbsoluteFill>
  );
};
