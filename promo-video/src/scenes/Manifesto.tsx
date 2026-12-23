import {AbsoluteFill, useCurrentFrame} from "remotion";
import {tween} from "../motion";
import {INK, SERIF} from "../theme";

const LINES = [
  "Coding agents are powerful, but scattered:",
  "each with its own login, its own history and its own limits.",
  "",
  "Worse Harness puts one desktop app in front of all of them.",
  "It owns the transcript, shares one memory",
  "and hands the work on when an agent runs out.",
  "",
  "A single native app, written in Rust.",
  "No Electron. Open source.",
];

export const Manifesto = () => {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{justifyContent: "center", alignItems: "center", fontFamily: SERIF, fontSize: 46, color: INK, transform: `translateY(${45 - frame * 0.55}px)`}}>
      {LINES.map((line, i) => {
        const t = tween(frame, 6 + i * 13, 22);
        return (
          <div key={i} style={{minHeight: line ? 68 : 34, opacity: t, filter: `blur(${(1 - t) * 16}px)`}}>
            {line}
          </div>
        );
      })}
    </AbsoluteFill>
  );
};
