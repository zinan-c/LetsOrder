import { useRef, type FormEvent } from 'react';
import type { DishRecommendation, MenuItem } from '../types/menu';
import AccessibleDialog from './AccessibleDialog';

const categoryOptions = [
  'Main',
  'Protein',
  'Vegetables',
  'Snack',
  'Dessert',
  'Drink',
  'Other',
];

const unitOptions = [
  'plates',
  'boxes',
  'cups',
  'pot',
  'servings',
  'pieces',
  'bags',
];

export interface DishEditorDraft {
  name: string;
  category: string;
  quantity: string;
  unit: string;
  status: MenuItem['status'];
  ownerName: string;
  referenceUrl: string;
  note: string;
}

interface DishEditorModalProps {
  chefRecommendations: DishRecommendation[];
  draft: DishEditorDraft;
  editingItem: MenuItem | null;
  isLoadingRecommendations: boolean;
  isSaving: boolean;
  ownerOptions: string[];
  saveError: string | null;
  onApplyRecommendation: (item: DishRecommendation) => void;
  onClose: () => void;
  onDraftChange: (changes: Partial<DishEditorDraft>) => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
}

export default function DishEditorModal({
  chefRecommendations,
  draft,
  editingItem,
  isLoadingRecommendations,
  isSaving,
  ownerOptions,
  saveError,
  onApplyRecommendation,
  onClose,
  onDraftChange,
  onSubmit,
}: DishEditorModalProps) {
  const isEditing = Boolean(editingItem);
  const editorTitle = isEditing ? 'Update this dish' : 'Add a new dish';
  const firstFieldRef = useRef<HTMLInputElement | null>(null);

  return (
    <AccessibleDialog
      initialFocusRef={firstFieldRef}
      labelledBy="dish-editor-title"
      onClose={onClose}
    >
      <form
        className="dish-editor-modal dish-editor-with-recommendations"
        onSubmit={onSubmit}
      >
        <div className="panel-header">
          <div>
            <p className="card-kicker">Dish editor</p>
            <h2 id="dish-editor-title">{editorTitle}</h2>
          </div>
          <button
            aria-label="Close dish editor"
            className="icon-button"
            type="button"
            onClick={onClose}
          >
            ×
          </button>
        </div>

        <label>
          Dish name
          <input
            autoFocus
            name="name"
            placeholder="Crispy tofu"
            ref={firstFieldRef}
            value={draft.name}
            onChange={(event) => onDraftChange({ name: event.target.value })}
          />
        </label>

        <label>
          Category
          <select
            name="category"
            value={draft.category}
            onChange={(event) => onDraftChange({ category: event.target.value })}
          >
            {categoryOptions.map((category) => (
              <option key={category} value={category}>
                {category}
              </option>
            ))}
          </select>
        </label>

        <div className="split-fields">
          <label>
            Qty
            <input
              name="quantity"
              placeholder="1"
              value={draft.quantity}
              onChange={(event) => onDraftChange({ quantity: event.target.value })}
            />
          </label>
          <label>
            Unit
            <select
              name="unit"
              value={draft.unit}
              onChange={(event) => onDraftChange({ unit: event.target.value })}
            >
              {unitOptions.map((unit) => (
                <option key={unit} value={unit}>
                  {unit}
                </option>
              ))}
            </select>
          </label>
        </div>

        <label>
          Status
          <select
            name="status"
            value={draft.status}
            onChange={(event) =>
              onDraftChange({ status: event.target.value as MenuItem['status'] })
            }
          >
            <option value="planned">Planned</option>
            <option value="prepared">Prepared</option>
            <option value="done">Done</option>
            <option value="cancelled">Cancelled</option>
          </select>
        </label>

        <label>
          Chef
          <select
            name="owner_name"
            value={draft.ownerName}
            onChange={(event) => onDraftChange({ ownerName: event.target.value })}
          >
            {ownerOptions.map((owner) => (
              <option key={owner} value={owner}>
                {owner}
              </option>
            ))}
          </select>
        </label>

        <label>
          Reference link
          <input
            name="reference_url"
            placeholder="Paste a link or share text"
            value={draft.referenceUrl}
            onChange={(event) =>
              onDraftChange({ referenceUrl: event.target.value })
            }
          />
        </label>

        <label>
          Notes
          <textarea
            name="note"
            placeholder="Any prep details?"
            value={draft.note}
            onChange={(event) => onDraftChange({ note: event.target.value })}
          />
        </label>

        {saveError ? <p className="error">{saveError}</p> : null}

        <div className="action-row modal-actions">
          <button disabled={isSaving} type="submit">
            {isSaving ? 'Saving...' : isEditing ? 'Save changes' : 'Add to menu'}
          </button>
          <button className="ghost-button" type="button" onClick={onClose}>
            Cancel
          </button>
        </div>

        <aside className="dish-recommendations">
          <p className="card-kicker">Recommend</p>
          <h3>{draft.ownerName ? `${draft.ownerName}'s dishes` : 'Choose a Chef'}</h3>
          {isLoadingRecommendations ? (
            <p className="empty-panel-note">Loading recommendations...</p>
          ) : chefRecommendations.length > 0 ? (
            <div className="recommendation-list">
              {chefRecommendations.map((item) => (
                <button
                  className="recommendation-card"
                  key={item.dish_key}
                  type="button"
                  onClick={() => onApplyRecommendation(item)}
                >
                  <strong>{item.name}</strong>
                  <span>
                    {item.category ?? 'Other'} · {item.quantity} {item.unit}
                  </span>
                  <span className="recommendation-rating">
                    {item.average_rating
                      ? `★ ${item.average_rating.toFixed(1)} · ${item.rating_count} rating${
                          item.rating_count === 1 ? '' : 's'
                        }`
                      : 'No rating yet'}
                  </span>
                </button>
              ))}
            </div>
          ) : (
            <p className="empty-panel-note">No previous dishes for this Chef yet.</p>
          )}
        </aside>
      </form>
    </AccessibleDialog>
  );
}
