import {AbsoluteFill, Img, Sequence, staticFile, useCurrentFrame} from "remotion";
import {enter, tween} from "../motion";
import {Headline} from "../parts/Ui";
import {LINE, useTheme} from "../theme";

const SHOTS = [
  {file: "widgets-grid.webp", title: "Your desk, your layout", sub: "Chats, terminal, git, files and browser as widgets", tilt: -9, focus: "50% 50%"},
  {file: "live-code-dark.webp", title: "See every line it touches", sub: "Live code follows the agent's reads and edits", tilt: 9, focus: "85% 30%"},
  {file: "screen-live-dark.webp", title: "Computer use, in plain sight", sub: "Its screen, its pointer, every click and keystroke", tilt: -9, focus: "88% 40%"},
];

const Screen = ({shot}: {shot: (typeof SHOTS)[number]}) => {
  const frame = useCurrentFrame();
  const theme = useTheme();
  const arrive = tween(frame, 0, 34);
  const zoom = 1 + tween(frame, 60, 66) * 0.28;
  return (
    <AbsoluteFill style={{opacity: tween(frame, 0, 12) * (1 - tween(frame, 120, 10))}}>
      <Headline title={shot.title} sub={shot.sub} start={4} top={52} />
      <AbsoluteFill style={{perspective: 1800}}>
        <div style={{position: "absolute", left: 300, top: 250, width: 1320, borderRadius: 24, overflow: "hidden", border: `1.5px solid ${LINE}`, boxShadow: `0 40px 140px rgba(0,0,0,0.7), 0 0 90px ${theme.accent}30`, transform: `rotateY(${shot.tilt * (1.4 - arrive)}deg) rotateX(${(1 - arrive) * 14}deg) translateY(${(1 - arrive) * 160}px)`, ...{opacity: enter(frame, 0).opacity}}}>
          <Img src={staticFile(shot.file)} style={{display: "block", width: "100%", transform: `scale(${zoom})`, transformOrigin: shot.focus}} />
        </div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
};

export const Showcase = () => (
  <AbsoluteFill>
    {SHOTS.map((shot, i) => (
      <Sequence key={shot.file} from={i * 130} durationInFrames={130}>
        <Screen shot={shot} />
      </Sequence>
    ))}
  </AbsoluteFill>
);
