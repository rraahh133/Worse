import {ComponentType} from "react";
import {AbsoluteFill, Audio, Sequence, interpolate, staticFile, useCurrentFrame} from "remotion";
import {tween} from "./motion";
import {Aurora} from "./parts/Aurora";
import {Comet} from "./parts/Comet";
import {THEMES, ThemeContext, ThemeName} from "./theme";
import {SCENES, TOTAL, startOf} from "./timeline";
import {Intro} from "./scenes/Intro";
import {Ask} from "./scenes/Ask";
import {Picker} from "./scenes/Picker";
import {Failover} from "./scenes/Failover";
import {Orchestra} from "./scenes/Orchestra";
import {Memory} from "./scenes/Memory";
import {Showcase} from "./scenes/Showcase";
import {Phone} from "./scenes/Phone";
import {Manifesto} from "./scenes/Manifesto";
import {Verbs} from "./scenes/Verbs";
import {Outro} from "./scenes/Outro";

const VIEWS: Record<string, ComponentType> = {
  intro: Intro,
  ask: Ask,
  picker: Picker,
  failover: Failover,
  orchestra: Orchestra,
  memory: Memory,
  showcase: Showcase,
  phone: Phone,
  manifesto: Manifesto,
  verbs: Verbs,
  outro: Outro,
};

const Shot = ({id, length}: {id: string; length: number}) => {
  const frame = useCurrentFrame();
  const View = VIEWS[id];
  const arrive = id === "intro" ? 1 : tween(frame, 0, 14);
  const leave = id === "outro" ? 0 : tween(frame, length - 10, 10);
  const scale = 1 + (frame / length) * 0.025 + leave * 0.05 - (1 - arrive) * 0.04;
  return (
    <AbsoluteFill style={{opacity: arrive * (1 - leave), transform: `scale(${scale})`, filter: `blur(${(1 - arrive) * 14 + leave * 14}px)`}}>
      <View />
    </AbsoluteFill>
  );
};

const Sky = () => {
  const frame = useCurrentFrame();
  const at = startOf;
  const level = interpolate(
    frame,
    [0, 110, 180, at("failover"), at("showcase") - 20, at("showcase") + 30, at("manifesto"), at("verbs") + 20, at("outro"), at("outro") + 60, TOTAL - 30, TOTAL],
    [0, 0, 1, 0.55, 0.55, 0.3, 0.75, 1.15, 0.9, 0.55, 0.55, 0],
    {extrapolateLeft: "clamp", extrapolateRight: "clamp"},
  );
  return <Aurora level={level} />;
};

export const Promo = ({theme}: {theme: ThemeName}) => (
  <ThemeContext.Provider value={THEMES[theme]}>
    <AbsoluteFill style={{backgroundColor: "#000"}}>
      <Sky />
      {SCENES.map((scene) => (
        <Sequence key={scene.id} from={scene.from} durationInFrames={scene.length}>
          <Shot id={scene.id} length={scene.length} />
        </Sequence>
      ))}
      {SCENES.slice(1).map((scene, i) => (
        <Comet key={scene.id} start={scene.from - 12} from={i % 2 ? [2050, 180] : [-130, 260]} via={[960, i % 2 ? 40 : 620]} to={i % 2 ? [-130, 520] : [2050, 330]} />
      ))}
      <Audio src={staticFile("soundtrack.wav")} />
    </AbsoluteFill>
  </ThemeContext.Provider>
);
