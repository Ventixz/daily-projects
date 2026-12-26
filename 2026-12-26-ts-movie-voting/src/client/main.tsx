import { useState, useSyncExternalStore, type FormEvent } from 'react';
import { createRoot } from 'react-dom/client';
import type { Choice, Match } from '../core.ts';
import type { View } from '../protocol.ts';
import { Connection } from './connection.ts';
import { shownVote, type Model } from './model.ts';

const connection = new Connection();
const votes = (n: number) => `${n} ${n === 1 ? 'vote' : 'votes'}`;
const SIDES: readonly Choice[] = [0, 1];

function App() {
  const model = useSyncExternalStore(connection.subscribe, connection.snapshot);
  return (
    <main>
      <h1>Movie Night</h1>
      <div role="status" className="notice">
        {!model.online && (model.view ? 'Connection lost. Reconnecting…' : 'Connecting…')}
      </div>
      <div role="alert">
        {model.error && <p className="error">{model.error} <button onClick={() => connection.dismiss()}>Dismiss</button></p>}
      </div>
      {model.view && (model.role === 'host' ? <Host view={model.view} online={model.online} /> : <Voter model={model} view={model.view} />)}
    </main>
  );
}

function Winner({ title }: { title: string }) {
  return <div className="winner"><p>The winner is</p><h2>{title}</h2></div>;
}

function Voter({ model, view }: { model: Model; view: View }) {
  if (view.winner !== null) return <Winner title={view.winner} />;
  if (!view.pair) return <p className="lead">Waiting for the host to start.</p>;
  const mine = shownVote(model);
  return (
    <section aria-labelledby="ask">
      <h2 id="ask">Which one should we watch?</h2>
      <p className="lead">{view.remaining === 2 ? 'This is the final.' : `${view.remaining} movies left.`}</p>
      <div className="pair">
        {SIDES.map((side) => (
          <button key={`${view.round}-${side}`} className="movie" aria-pressed={mine === side} onClick={() => connection.vote(side)}>
            <span className="title">{view.pair![side]}</span>
            <span className="mark">{mine === side ? '✓ Your vote' : 'Vote'}</span>
          </button>
        ))}
      </div>
      <p className="hint">
        {model.pending ? (model.online ? 'Sending…' : 'Your vote will be sent when you’re back online.')
          : mine === null ? votes(view.voteCount) + ' so far.' : `${votes(view.voteCount)} so far. You can change yours until the match ends.`}
      </p>
    </section>
  );
}

function Host({ view, online }: { view: View; online: boolean }) {
  const [editing, setEditing] = useState(false);
  const [sentAt, setSentAt] = useState<number | null>(null);
  // Close the form when the new tournament arrives, not on submit: a refused list must stay to be fixed.
  if (sentAt !== null && view.round > sentAt && !view.history?.length) {
    setSentAt(null);
    setEditing(false);
  }
  const counts = view.tally ?? [0, 0];
  const total = counts[0] + counts[1];
  const form = <StartForm online={online} replacing={view.pair !== null} onSent={() => setSentAt(view.round)} />;
  if (!view.pair && view.winner === null) return form;
  return (
    <>
      {view.winner !== null && <Winner title={view.winner} />}
      {view.pair && (
        <section aria-labelledby="match">
          <h2 id="match">{view.remaining === 2 ? 'The final' : 'Now voting'}</h2>
          <p className="lead">{votes(total)} in.</p>
          <div className="pair">
            {SIDES.map((side) => (
              <div key={side} className="movie score">
                <span className="title">{view.pair![side]}</span>
                <span className="count">{counts[side]}</span>
                <meter min={0} max={Math.max(1, total)} value={counts[side]} aria-label={`Votes for ${view.pair![side]}`} />
              </div>
            ))}
          </div>
          <button className="primary" disabled={!online} onClick={() => connection.next(view.round)}>
            {counts[0] === counts[1] ? 'End as a tie' : 'End match'}
          </button>
          {counts[0] === counts[1] && <p className="hint">In a tie, both movies go to the back of the queue.</p>}
          {!!view.queue?.length && <p className="hint">Up next: {view.queue.join(', ')}</p>}
        </section>
      )}
      {!!view.history?.length && <Results history={view.history} />}
      {editing ? form : <button onClick={() => setEditing(true)}>New tournament</button>}
    </>
  );
}

function Results({ history }: { history: readonly Match[] }) {
  return (
    <section aria-labelledby="results">
      <h2 id="results">Results</h2>
      <ol className="results" reversed>
        {history.toReversed().map((m) => (
          <li key={m.round}>
            <Score match={m} side={0} /> vs <Score match={m} side={1} />{m.winner === null && ' (tie)'}
          </li>
        ))}
      </ol>
    </section>
  );
}

function Score({ match, side }: { match: Match; side: Choice }) {
  return <span className={match.winner === match.pair[side] ? 'won' : undefined}>{match.pair[side]} {match.tally[side]}</span>;
}

function StartForm({ online, replacing, onSent }: { online: boolean; replacing: boolean; onSent: () => void }) {
  const [text, setText] = useState('');
  const submit = (event: FormEvent) => {
    event.preventDefault();
    connection.start(text.split('\n'));
    onSent();
  };
  return (
    <form onSubmit={submit}>
      <label htmlFor="movies">Movies, one per line</label>
      <textarea id="movies" rows={8} value={text} onChange={(e) => setText(e.target.value)} />
      {replacing && <p className="hint">This ends the tournament that’s running now.</p>}
      <button className="primary" disabled={!online}>Start voting</button>
    </form>
  );
}

createRoot(document.getElementById('root')!).render(<App />);
