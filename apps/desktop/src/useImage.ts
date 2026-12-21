import { useEffect, useState } from "react";
import { api } from "./api";

export function useImage(projectId: string, id?: string | null, source: "output" | "reference" = "output") {
  const [image, setImage] = useState({ key: "", src: "", error: "" });
  const key = [projectId, source, id].join("/");
  useEffect(() => {
    if (!id) {
      setImage({ key, src: "", error: "" });
      return;
    }
    let active = true;
    const load = source === "reference" ? api.referenceImage : api.image;
    load(projectId, id).then(src => {
      if (active) setImage({ key, src, error: "" });
    }).catch(e => {
      if (active) setImage({ key, src: "", error: String(e) });
    });
    return () => { active = false; };
  }, [key, projectId, id, source]);
  return image.key === key ? image : { src: "", error: "" };
}
