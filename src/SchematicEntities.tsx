import { useMemo, useState } from "react";
import type { SchematicEntity } from "./SchematicBlockRenderer";
import "./SchematicEntities.css";

const coordinate = new Intl.NumberFormat("zh-CN", { maximumFractionDigits: 3, useGrouping: false });

export function entityTitle(entity: SchematicEntity) {
  const type = entity.name || entity.id.replace(/^minecraft:/, "");
  return entity.customName ? entity.customName + "（" + type + "）" : type;
}

export function entityLocation(entity: SchematicEntity) {
  const [x, y, z] = entity.position.map(value => coordinate.format(value));
  return "X " + x + " | Y " + y + " | Z " + z;
}

const pageSize = 100;

export default function SchematicEntities({ entities, selected, onLocate }: {
  entities: SchematicEntity[];
  selected: number;
  onLocate: (index: number) => void;
}) {
  const [open, setOpen] = useState(false);
  const [search, setSearch] = useState("");
  const [limit, setLimit] = useState(pageSize);
  const query = search.trim().toLowerCase();
  const rows = useMemo(() => {
    if (!open) return [];
    return entities.flatMap((entity, index) => {
      const fields = [entity.name, entity.id, entity.customName, entity.item, entity.region];
      return !query || fields.some(field => field?.toLowerCase().includes(query)) ? [index] : [];
    });
  }, [open, entities, query]);

  return (
    <details className="schematic-entities" onToggle={event => setOpen(event.currentTarget.open)}>
      <summary>实体列表（{entities.length.toLocaleString()}）</summary>
      {open && <>
        <div className="resource-preview-controls">
          <input type="search" aria-label="搜索实体" placeholder="搜索名称、ID、物品或区域" value={search}
            onChange={event => { setSearch(event.currentTarget.value); setLimit(pageSize); }} />
          <span role="status">匹配 {rows.length.toLocaleString()} 个</span>
        </div>
        <div className="entity-rows">
          {rows.slice(0, limit).map(index => {
            const entity = entities[index];
            return (
              <button type="button" key={index} aria-pressed={selected === index} onClick={() => onLocate(index)}>
                <span>
                  <strong>{entityTitle(entity)}</strong>
                  {entity.passenger && "（乘客）"}
                  {!entity.modeled && "（位置标记）"}
                  <small>{entity.id}{entity.item && " | " + entity.item}</small>
                </span>
                <span>
                  {entityLocation(entity)}
                  <small>{entity.region && entity.region + " | "}朝向 {coordinate.format(entity.yaw)}°</small>
                </span>
                <span>定位</span>
              </button>
            );
          })}
          {rows.length > limit && <button type="button" onClick={() => setLimit(limit + pageSize)}>显示更多</button>}
        </div>
      </>}
    </details>
  );
}
