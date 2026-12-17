import './amorce';
import './monaco';
import '@gorules/jdm-editor/dist/style.css';
import './styles.css';

import { createRoot } from 'react-dom/client';

import { Racine } from './App';

createRoot(document.getElementById('racine')!).render(<Racine />);
