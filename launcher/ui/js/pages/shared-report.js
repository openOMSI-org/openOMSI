import { html } from '../../vendor/preact-htm.js';
import { toast } from '../store.js';
import { t } from '../i18n.js';
import { call } from '../api.js';
import { Button } from '../ui.js';

/** An e-mail to the project, which the player reads and sends. */
export const Report = ({ told, name, member }) => html`<${Button} small kind="ghost" icon="alert" title="Report this name" onClick=${() => call('report_name', { company: told.id, name, member: member || '' }).then(() => toast(t('Your mail program opens. Read the message, complete it and send it.')), (e) => toast(t(e.message), 'error'))} />`;
