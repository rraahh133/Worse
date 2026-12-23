import data from "./timeline.json";

export const FPS = data.fps;

export const SCENES = data.scenes.reduce<{id: string; from: number; length: number}[]>((list, [id, length]) => {
  const last = list[list.length - 1];
  return [...list, {id: id as string, from: last ? last.from + last.length : 0, length: length as number}];
}, []);

export const TOTAL = SCENES.reduce((sum, scene) => sum + scene.length, 0);

export const startOf = (id: string) => SCENES.find((scene) => scene.id === id)?.from ?? 0;
