import React from "react";
import {
  AbsoluteFill,
  OffthreadVideo,
  interpolate,
  spring,
  staticFile,
  useCurrentFrame,
  useVideoConfig,
} from "remotion";
import { WallpaperBackdrop } from "../components/WallpaperBackdrop";
import { FONT_MONO, FONT_SANS } from "../fonts";

/**
 * Scene 3 (12.50s – 20.00s / 450 frames @ 60fps, True 4K 3840x2160):
 * Full 100% uncropped Retina desktop showing Neevash (@neevash) and Deven (@d3xvn)
 * typing live in their composers (green Send button + live "is typing…" indicator)
 * and sending real messages across two native Rust processes.
 */
export const LiveDmScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const enter = spring({
    frame,
    fps,
    config: { damping: 24, stiffness: 130, mass: 0.9 },
  });
  const fadeIn = interpolate(frame, [0, 18], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const fadeOut = interpolate(frame, [390, 408], [1, 0], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const noteOpacity = interpolate(frame, [45, 75], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  // Native 4K exact 1800:1169 display aspect ratio -> 2736 x 1776 (zero cropping!)
  const w = 2736;
  const h = 1776;

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, opacity: fadeIn * fadeOut }}>
      <WallpaperBackdrop blurPx={28} dimOpacity={0.22} />

      <AbsoluteFill
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          gap: 32,
          transform: `translateY(${interpolate(enter, [0, 1], [20, 0])}px)`,
        }}
      >
        <div
          style={{
            width: w,
            display: "flex",
            justifyContent: "space-around",
            alignItems: "center",
          }}
        >
          <div
            style={{
              backgroundColor: "rgba(15, 17, 23, 0.82)",
              backdropFilter: "blur(32px)",
              border: "2px solid rgba(255, 255, 255, 0.12)",
              borderRadius: 999,
              padding: "12px 36px",
              fontSize: 34,
              color: "#FFFFFF",
              fontWeight: 600,
            }}
          >
            Neevash{" "}
            <span style={{ fontFamily: FONT_MONO, fontSize: 30, color: "rgba(203, 213, 225, 0.78)", fontWeight: 500 }}>
              @neevash
            </span>
          </div>
          <div
            style={{
              backgroundColor: "rgba(15, 17, 23, 0.82)",
              backdropFilter: "blur(32px)",
              border: "2px solid rgba(255, 255, 255, 0.12)",
              borderRadius: 999,
              padding: "12px 36px",
              fontSize: 34,
              color: "#FFFFFF",
              fontWeight: 600,
            }}
          >
            Deven{" "}
            <span style={{ fontFamily: FONT_MONO, fontSize: 30, color: "rgba(203, 213, 225, 0.78)", fontWeight: 500 }}>
              @d3xvn
            </span>
          </div>
        </div>

        <div
          style={{
            width: w,
            height: h,
            borderRadius: 28,
            overflow: "hidden",
            backgroundColor: "#0d0f14",
            border: "2px solid rgba(255, 255, 255, 0.15)",
            boxShadow: "0 48px 112px rgba(0, 0, 0, 0.52)",
          }}
        >
          <OffthreadVideo
            src={staticFile("two_client_dm.mp4")}
            startFrom={18} // 0.30s -> 7.80s captures full Neevash & Deven live composer typing + sends!
            muted
            style={{
              width: "100%",
              height: "100%",
              objectFit: "contain",
              display: "block",
            }}
          />
        </div>

        <div
          style={{
            opacity: noteOpacity,
            backgroundColor: "rgba(15, 17, 23, 0.80)",
            backdropFilter: "blur(32px)",
            border: "2px solid rgba(255, 255, 255, 0.11)",
            borderRadius: 999,
            padding: "16px 44px",
            fontSize: 34,
            fontWeight: 500,
            color: "rgba(241, 245, 249, 0.90)",
          }}
        >
          Live working chat &amp; calling{" "}
          <span style={{ color: "rgba(203, 213, 225, 0.72)", fontWeight: 400 }}>
            · Stream Chat
          </span>
        </div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
};
