import React from "react";
import { AbsoluteFill, Img, staticFile } from "remotion";

interface WallpaperBackdropProps {
  blurPx?: number;
  dimOpacity?: number;
}

/**
 * Clean, grounded backdrop built directly from the user's real sunset desktop photo.
 * Zero neon glows, zero synthetic AI backdrops.
 */
export const WallpaperBackdrop: React.FC<WallpaperBackdropProps> = ({
  blurPx = 14,
  dimOpacity = 0.28,
}) => {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0a0b10", overflow: "hidden" }}>
      <Img
        src={staticFile("wallpaper.jpg")}
        style={{
          width: "100%",
          height: "100%",
          objectFit: "cover",
          transform: "scale(1.06)", // prevent blur edge bleed
          filter: `blur(${blurPx}px) saturate(1.04)`,
        }}
      />
      <AbsoluteFill
        style={{
          background: `linear-gradient(180deg, rgba(9, 10, 15, ${dimOpacity + 0.06}) 0%, rgba(9, 10, 15, ${dimOpacity}) 50%, rgba(9, 10, 15, ${dimOpacity + 0.14}) 100%)`,
        }}
      />
    </AbsoluteFill>
  );
};
