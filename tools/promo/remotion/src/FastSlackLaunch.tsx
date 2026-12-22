import React from "react";
import { AbsoluteFill, Audio, Sequence, staticFile } from "remotion";
import { ColdStartScene } from "./scenes/ColdStartScene";
import { ShowcaseScene } from "./scenes/ShowcaseScene";
import { LiveDmScene } from "./scenes/LiveDmScene";
import { EndMetricsScene } from "./scenes/EndMetricsScene";

/**
 * Main 28.50s (1710 frames @ 60fps, True 4K 3840x2160) Launch Video:
 *   0.00s –  8.00s (0..480)    : Side-by-side cold start (Slack vs Rust Slack)
 *   8.00s – 12.50s (480..750)  : Full uncropped desktop showcase (with Huddle card + inline image)
 *  12.50s – 20.00s (750..1200) : Live two-client typing & DM (Neevash & Deven)
 *  20.00s – 28.50s (1200..1710): Clean Before/After metrics end screen (~6.6s hold)
 */
export const FastSlackLaunch: React.FC = () => {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0a0b10" }}>
      <Audio src={staticFile("lyria_master.wav")} />

      <Sequence from={0} durationInFrames={480}>
        <ColdStartScene />
      </Sequence>

      <Sequence from={480} durationInFrames={270}>
        <ShowcaseScene />
      </Sequence>

      <Sequence from={750} durationInFrames={450}>
        <LiveDmScene />
      </Sequence>

      <Sequence from={1200} durationInFrames={510}>
        <EndMetricsScene />
      </Sequence>
    </AbsoluteFill>
  );
};
