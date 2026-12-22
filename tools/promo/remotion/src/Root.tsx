import React from "react";
import { Composition, Still } from "remotion";
import { FastSlackLaunch } from "./FastSlackLaunch";
import { FastSlackThumbnail } from "./FastSlackThumbnail";

export const RemotionRoot: React.FC = () => {
  return (
    <>
      <Composition
        id="FastSlackLaunch"
        component={FastSlackLaunch}
        durationInFrames={1710} // 28.50s @ 60fps
        fps={60}
        width={1920}
        height={1080}
      />
      <Still
        id="FastSlackThumbnail"
        component={FastSlackThumbnail}
        width={1920}
        height={1080}
      />
    </>
  );
};
