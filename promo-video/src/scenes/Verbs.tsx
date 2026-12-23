import {AbsoluteFill, useCurrentFrame} from "remotion";
import {enter, tween} from "../motion";
import {INK, SERIF, useTheme} from "../theme";

const VERBS = ["Code", "Build", "Delegate", "Ship"];
const HOLD = 38;

export const Verbs = () => {
  const frame = useCurrentFrame();
  const theme = useTheme();
  const index = Math.min(VERBS.length - 1, Math.floor(frame / HOLD));
  const local = frame - index * HOLD;
  return (
    <AbsoluteFill style={{justifyContent: "center", alignItems: "center", fontFamily: SERIF, fontSize: 140, color: INK, textShadow: `0 0 40px ${theme.accent}88`}}>
      <div style={{display: "flex", gap: 34, opacity: tween(frame, 0, 12)}}>
        <span>Harness</span>
        <span style={{fontWeight: 600, width: 560, color: "#fff", ...enter(local, 0, 12, 46)}}>{VERBS[index]}</span>
      </div>
    </AbsoluteFill>
  );
};
